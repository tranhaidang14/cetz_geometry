# Architecture

Cetz Geometry is a client-side Yew application compiled to WebAssembly. All state lives in memory; there is no backend or persistence layer. Geometry is stored in canvas pixel coordinates (`x` right, `y` down), while CeTZ/Typst output uses scaled units with the Y axis negated.

## Module map

| Module | Responsibility |
| --- | --- |
| `src/main.rs` | Calls `cetz_geometry::run()`. |
| `src/lib.rs` | Declares modules and starts the Yew renderer. |
| `src/app.rs` | `App` and `ToolBar` components, side-panel UI, pointer/keyboard callbacks, selection/move/scale/import interaction orchestration. |
| `src/models.rs` | Serializable-style data types: `Point`, `PointStyle`, `Shape`, `ShapeObj`, `ShapeStyle`, `Mode`, `LineKind`, `DashStyle`, `LabelPosition`, `LineCap`, `LineJoin`. |
| `src/state.rs` | Interaction state (`Selection`, `Pending`, `SweepState`, `ScaleDragState`, `SelectionBox`, `Snapshot`) and stateful operations: add point/shape, undo stack, delete, overlap merging, point/shape remapping. |
| `src/geometry.rs` | Shape resolution, hit testing, snapping targets, intersections, convex hull, selection bounds/rectangle hit tests, line clipping, label anchor calculations. |
| `src/render.rs` | Canvas 2D rendering: background dashed grid, shapes/fills/highlights, construction previews, sweep box, snapping markers, points/labels, selection box and scale handle. |
| `src/export.rs` | CeTZ/Typst export helpers, identifier/label formatting, object bounds for the optional grid, and `generate_cetz_code`. |
| `src/cetz_import.rs` | Lenient lexer/parser for exported CeTZ/Typst snippets and conversion into `ImportedDrawing` (`points`, `shapes`), including fit-to-view scaling. |
| `src/style.rs` | Hex color normalization/parsing, RGBA conversion, dash parsing, and number formatting shared by UI, renderer, and exporter. |
| `src/constants.rs` | Shared hit/snap radii, selection/scale bounds, export unit scale, and grid spacing. |
| `style.css` | Layout and visual styling for canvas, toolbar, and side panel. |
| `index.html` | Trunk entry HTML loading `style.css`. |

## State model

The `App` component owns Yew state handles for the drawing and UI:

- `points: Vec<Option<Point>>` and `shapes: Vec<Option<ShapeObj>>` — object tables. Deleted entries become `None`; indices remain stable so references between points/shapes stay valid until an overlap merge remaps them.
- `mode: Mode` and `pending: Pending` — active tool and partial input (up to three point indices or a reference shape for constructions).
- `selection: Selection` — sets of selected point and shape indices.
- `undo_stack: Vec<Snapshot>` — capped snapshots of the point/shape tables.
- Transient interaction state: selection drag anchor, scale drag data, sweep rectangle, cursor position, drag undo marker, and resize tick.
- Export/import UI state: `export_grid`, `import_code`, `import_status`, and clipboard feedback.

`Shape` variants store only point/shape indices. For example, a circle stores `center` and `through` point indices, and a parallel line stores its through-point and reference-shape indices. Actual coordinates and angles are resolved on demand by `geometry::resolve_shape`, so constructions update automatically as points move.

## Interaction flow

1. **Pointer down** (`app.rs`): hit-tests points, the selection scale handle, shapes, or empty space. Select-tool actions set capture drag anchors accordingly; construction tools use `pick_or_create_point` / snapping.
2. **Pointer move**: updates point/shape positions directly during move or scale drags, records one undo snapshot on the first actual change, and refreshes cursor previews for construction tools. Hovering the corner handle switches to a resize cursor.
3. **Pointer up**: finalizes sweep selection, releases pointer capture, resets drag state, and runs `merge_overlaps` unless the gesture was a scale (so shrinking does not destroy topology by merging close points).
4. **Rendering**: a `use_effect_with` bundle of point/shape/mode/pending/cursor/selection/sweep/resize state repaints the full canvas through `render::draw_canvas`. Labels and selection overlays are drawn in screen space, and DPR scaling keeps drawing crisp on high-density displays.
5. **Keyboard**: a window `keydown` listener handles `Ctrl/Cmd+Z`, Delete/Backspace, and tool shortcuts. It ignores events from `INPUT`/`TEXTAREA` and avoids interfering with active `<select>` controls.

## Coordinate systems

- **Editor/canvas**: pixels, origin at the top-left, `y` increasing downward.
- **CeTZ export**: `EXPORT_PX_PER_UNIT = 100.0`, so 100 canvas pixels map to 1 CeTZ unit. Exported coordinates use `(x / 100, -y / 100)` because Typst's Y axis points up.
- **Grid**: `GRID_SPACING = 40.0` canvas pixels. The on-canvas background grid spans the whole viewport; exported grid lines only cover the grid-aligned bounds of visible exported objects (clipped to the canvas).
- **Import**: CeTZ coordinates are multiplied by 100 and Y is negated back into canvas coordinates. `ImportedDrawing::ensure_visible` then measures visible points/shapes and, if needed, centers and uniformly scales the drawing into the safe area between the toolbar and the style panel.

## Selection and scaling

Selection bounds come from all points referenced by selected points and shapes (`affected_selected_points`). Moving changes referenced points by the pointer delta. Scaling records the original coordinates of affected points and scales them around the box center by the ratio of pointer distance to starting pointer distance, clamped by `MIN_SCALE_FACTOR`/`MAX_SCALE_FACTOR`.

## CeTZ import pipeline

`cetz_import::import_cetz` tokenizes pasted Typst/CeTZ code, strips comments and exported `// Grid` lines, and parses:

- `let` bindings for coordinate pairs and scalar values
- `for ... in (...) { ... }` groups such as point-marker markers
- `line(...)`, `circle(...)`, and `content(...)` calls with named arguments
- colors, opacities, dash patterns, thicknesses, caps, and joins
- exported section comments (`// Point definitions`, `// Shapes`, `// Point markers`, `// Labels`)
- label content forms `[$A$]`, `[#("...")]`, and plain text

It reconstructs points, shapes, labels, and approximate point-label positions. Imported lines become line/segment shapes; circles are mapped to center/through points using the nearest point at the parsed radius when possible, otherwise a hidden support point. Unsupported Typst constructs are ignored rather than failing the whole import whenever possible.

## Extending the app

- **New construction shape**: add a `Shape` variant in `models.rs`, handle it in shape remapping/equivalence (`state.rs`), shape resolution and point collection (`geometry.rs`), export (`export.rs`), and tool handling (`app.rs`).
- **New style property**: add it to the relevant style struct in `models.rs`, apply it in `render.rs`, export it in `export.rs`, and parse it in `cetz_import.rs` if it should round-trip.
- **New tool**: add a `Mode` variant and shortcut mapping in `app.rs`, implement pointer handling, and optionally render a construction preview in `render.rs`.
