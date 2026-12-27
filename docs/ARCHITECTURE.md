# Architecture

Cetz Geometry is a client-side Yew application compiled to WebAssembly. All state lives in memory; there is no backend or persistence layer. Geometry is stored in canvas pixel coordinates (`x` right, `y` down), while CeTZ/Typst output uses scaled units with the Y axis negated.

## Module map

| Module | Responsibility |
| --- | --- |
| `src/main.rs` | Calls `cetz_geometry::run()`. |
| `src/lib.rs` | Declares modules and starts the Yew renderer. |
| `src/app.rs` | `App` and `ToolBar` components, side-panel UI, image export dialog, pointer/keyboard callbacks, selection/move/scale/import interaction orchestration. |
| `src/models.rs` | Serializable-style data types: `Point`, `PointStyle`, `Shape`, `ShapeObj`, `ShapeStyle`, `Mode`, `LineKind`, `DashStyle`, `LabelPosition`, `LineCap`, `LineJoin`. |
| `src/state.rs` | Interaction state (`Selection`, `Pending`, `SweepState`, `ScaleDragState`, `SelectionBox`, `Snapshot`) and stateful operations: add point/shape, undo stack, delete, overlap merging, point/shape remapping. |
| `src/geometry.rs` | Shape resolution, hit testing, snapping targets, intersections, convex hull, selection bounds/rectangle hit tests, line clipping, label anchor calculations. |
| `src/render.rs` | Canvas 2D rendering: background dashed grid, shapes/fills/highlights, construction previews, sweep box, snapping markers, points/labels, selection box and scale handle, and hidden-canvas raster export for PNG/JPG images. |
| `src/export.rs` | CeTZ/Typst export helpers, identifier/label formatting, object bounds for the optional grid, and `generate_cetz_code`. |
| `src/cetz_import.rs` | Lenient lexer/parser for exported CeTZ/Typst snippets and conversion into `ImportedDrawing` (`points`, `shapes`), including fit-to-view scaling. |
| `src/style.rs` | Hex color normalization/parsing, RGBA conversion, dash parsing, and number formatting shared by UI, renderer, and exporter. |
| `src/constants.rs` | Shared hit/snap radii, selection/scale bounds, export unit scale, and grid spacing. |
| `style.css` | Layout and visual styling for canvas, toolbar, side panel, and image export dialog. |
| `index.html` | Trunk entry HTML loading `style.css` and installing browser helpers for clipboard image copy and file-saving fallbacks. |
| `desktop/build.rs` | Scans the Trunk `dist/` directory and generates an embedded static asset table for the native build. |
| `desktop/src/main.rs` | Native wry/tao window, `app://` custom protocol asset server, IPC bridge for saving `.typ` to Downloads, copying raster images to the system clipboard, and saving raster images through a native folder picker, plus the text-copy fallback bridge. |
| `scripts/build-desktop.sh` | Builds the release web bundle, then builds the native desktop executable. |

## State model

The `App` component owns Yew state handles for the drawing and UI:

- `points: Vec<Option<Point>>` and `shapes: Vec<Option<ShapeObj>>` — object tables. Deleted entries become `None`; indices remain stable so references between points/shapes stay valid until an overlap merge remaps them.
- `mode: Mode` and `pending: Pending` — active tool and partial input (up to three point indices or a reference shape for constructions).
- `selection: Selection` — sets of selected point and shape indices.
- `undo_stack: Vec<Snapshot>` — capped snapshots of the point/shape tables.
- Transient interaction state: selection drag anchor, scale drag data, sweep rectangle, cursor position, drag undo marker, and resize tick.
- Export/import UI state: `export_grid`, `import_code`, `import_status`, and clipboard feedback.
- Image export dialog state: open flag, normalized crop rectangle (`ExportCrop`), crop drag state, output width/height, aspect-ratio lock, PNG/JPG format, JPG quality, include-grid flag, clipboard/save progress notice, and any generation or action error.

`Shape` variants store only point/shape indices. For example, a circle stores `center` and `through` point indices, and a parallel line stores its through-point and reference-shape indices. Actual coordinates and angles are resolved on demand by `geometry::resolve_shape`, so constructions update automatically as points move.

## Interaction flow

1. **Pointer down** (`app.rs`): hit-tests points, the selection scale handle, shapes, or empty space. Select-tool actions set capture drag anchors accordingly; construction tools use `pick_or_create_point` / snapping.
2. **Pointer move**: updates point/shape positions directly during move or scale drags, records one undo snapshot on the first actual change, and refreshes cursor previews for construction tools. Hovering the corner handle switches to a resize cursor.
3. **Pointer up**: finalizes sweep selection, releases pointer capture, resets drag state, and runs `merge_overlaps` unless the gesture was a scale (so shrinking does not destroy topology by merging close points).
4. **Rendering**: a `use_effect_with` bundle of point/shape/mode/pending/cursor/selection/sweep/resize state repaints the full canvas through `render::draw_canvas`. Labels and selection overlays are drawn in screen space, and DPR scaling keeps drawing crisp on high-density displays.
5. **Keyboard**: a window `keydown` listener handles `Escape` (closes the image export dialog or clears pending construction points), `Ctrl/Cmd+Z` undo, Delete/Backspace, and tool shortcuts. It ignores events from `INPUT`/`TEXTAREA` and avoids interfering with active `<select>` controls.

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

## Image export pipeline

`render::render_image_data_url` creates a detached `<canvas>` at the requested output dimensions, applies the export `SourceRegion` (derived from the modal's draggable/resizable crop rectangle) as a canvas transform, renders the background, optional grid, shapes, points, and labels without editor overlays, and encodes it with `toDataURL` (`image/png` or JPEG with the selected quality). The modal preview renders the full canvas at up to 1600 pixels on the longest edge and overlays the editable crop box. Both export actions render only the selected source region at the full output resolution:

- **Copy to Clipboard** always renders PNG data, sends it through the desktop `__cetzDesktopCopyImage` bridge when available (which decodes and converts it to RGBA for `arboard`), or calls the browser `__cetzCopyImageToClipboard` helper using `navigator.clipboard.write` and `ClipboardItem`.
- **Save to Folder…** renders in the selected PNG/JPG format. In the desktop shell it passes the data URL through `__cetzDesktopSaveImageFile` over wry IPC; the native process opens a folder picker via `rfd`, decodes the base64 payload, and writes `cetz-drawing.png` or `cetz-drawing.jpg` into the chosen directory. In supported browsers `__cetzSaveImageToFile` uses `showSaveFilePicker` and writes the decoded blob to the selected path; otherwise it falls back to an `<a download>` element.

Completion, cancellation, and error states from both desktop IPC and browser helpers return to the app through `window.__cetzImageExportEvent(status)`, which updates the dialog notice or error area.

## Desktop packaging

`desktop/` is a separate workspace package (`cetz_geometry_desktop`) that wraps the compiled Yew app with wry and tao. It does not compile the Rust geometry logic natively; it embeds the release web artifacts produced by `trunk build --release`:

1. `desktop/build.rs` walks `../dist`, injects `include_bytes!` entries for every asset, and adds Cargo rerun directives so changes to the Trunk output trigger a rebuild. It fails with a clear message if `dist/index.html` is missing.
2. `desktop/src/main.rs` creates a 1280x800 tao window and a wry webview pointed at `app://localhost/`. A custom protocol handler maps `/` to `/index.html`, looks up embedded assets, and returns the correct MIME type (including `application/wasm`).
3. A small initialization script installs `__cetzDesktopSaveFile`, `__cetzDesktopSaveImageFile`, `__cetzDesktopCopyImage`, and `__cetzDesktopCopyText` bridges. The web app checks for these bridges first:
   - Text `.typ` exports are sent over wry IPC and written by the native process to `~/Downloads` (falling back to the home/current directory).
   - Raster image saves open a native folder picker (XDG desktop portal on Linux) via `rfd` and write the decoded PNG/JPG bytes there; cancelling reports a cancelled status instead of saving.
   - Raster image copy decodes the PNG payload with the `image` crate, converts it to RGBA, and writes it to the system clipboard with `arboard`. Text copy uses a hidden textarea + `document.execCommand("copy")` fallback when the bridge is available, while the browser build keeps using the Clipboard API.
4. Debug desktop builds enable the web inspector; release builds do not.

Because assets are embedded at compile time, always rebuild the web app before rebuilding the desktop package (`scripts/build-desktop.sh` does both).

## Extending the app

- **New construction shape**: add a `Shape` variant in `models.rs`, handle it in shape remapping/equivalence (`state.rs`), shape resolution and point collection (`geometry.rs`), export (`export.rs`), and tool handling (`app.rs`).
- **New style property**: add it to the relevant style struct in `models.rs`, apply it in `render.rs`, export it in `export.rs`, and parse it in `cetz_import.rs` if it should round-trip.
- **New tool**: add a `Mode` variant and shortcut mapping in `app.rs`, implement pointer handling, and optionally render a construction preview in `render.rs`.
