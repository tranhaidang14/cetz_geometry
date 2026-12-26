# Usage Guide

## Canvas tools

### Add Point
Click anywhere on the canvas to add a point. The cursor snaps to nearby existing points, shape intersections, lines, segments, and circles. Points are created with the default empty name, black fill, radius `4.0`, and visible marker.

### Select
- Click a point or shape to select it.
- Shift-click or Ctrl/Cmd-click toggles objects in the current selection.
- Drag selected objects to move them.
- Drag on empty space to sweep-select all objects intersecting the rectangle.
- Drag the square handle at the bottom-right corner of the selection bounding box to scale all affected points around the selection center. Scaling is proportional and clamped to a safe range.
- `Delete` or `Backspace` removes selected objects.
- Use the right panel to edit selected styles and names.

### Draw Line / Line Segment
Click two points. Clicking empty space creates a new point at the snapped or raw cursor position. An infinite line is clipped to the canvas when rendered and exported; a segment keeps its two endpoints.

### Parallel Line / Perpendicular Line
Either click a point and then a reference line/segment, or click a reference line/segment and then a point. Clicking empty space creates a point. The resulting construction stays linked to its point and reference shape and updates when either changes.

### Perpendicular Bisector
Click two distinct points to construct their perpendicular bisector as an infinite construction line.

### Angle Bisector
Click three points: a point on one arm, the vertex, and a point on the other arm. The construction references all three points and updates when they move.

### Circle
Click the center point and then a point on the circle. The circle is stored by center/through point references, so moving either point updates its radius.

## Styling and visibility

The right panel edits the first selected point and first selected shape. Multi-object fields apply to all selected objects of that type as supported by the editor.

Point options:

- Name and label text
- Color and radius
- Label position around the point (8 compass directions)
- Show/hide point marker
- Show/hide label

Shape options:

- Name
- Stroke color and thickness
- Dash style: solid, dashed, dotted, dash-dotted, or custom comma/space-separated values
- Stroke opacity
- Line cap and join
- Optional fill color and fill opacity
- Show/hide shape

Default point markers and shape strokes are black.

## Convex polygon

Select at least three non-collinear points and click **Make Convex Polygon**. The app computes the convex hull of the selected point set and adds segments connecting consecutive hull vertices.

## Undo

Every geometry-changing action pushes a snapshot of the full drawing. `Ctrl+Z` or `Cmd+Z` restores the previous snapshot, clears the current selection/pending tool state, and keeps up to 100 undo entries. Selection-only changes and mode switching do not create undo entries.

## CeTZ export

The **CeTZ Export** panel shows generated Typst code for the current drawing:

- **Copy Code** copies it to the clipboard.
- **Download .typ** downloads `cetz-drawing.typ`.
- **Include dashed grid** adds a dashed grid covering the grid-aligned bounding area of visible objects. The grid is clipped to the canvas and omitted when there are no visible objects or the visible bounds collapse. Infinite lines span the canvas, so they cause the grid to cover the full canvas.

## CeTZ import

Paste CeTZ/Typst code into the **Import from CeTZ** textarea and click **Import Code**. Import replaces the current drawing, can be undone with `Ctrl+Z`, and reports the number of imported points and shapes. If the imported drawing is outside the usable canvas area (between the toolbar and right panel), it is centered and shrunk to fit.

See [CETZ_FORMAT.md](CETZ_FORMAT.md) for supported syntax and round-trip limitations.
