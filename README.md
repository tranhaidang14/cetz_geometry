# Cetz Geometry

A browser-based plane-geometry sketchpad built with [Yew](https://yew.rs/) and rendered on an HTML canvas. It supports interactive constructions, per-object styling, selection and scaling, undo/redo snapshots, and round-tripping drawings as CeTZ/Typst code.

## Features

- **Interactive geometry tools**: Add Point, Select, Draw Line, Line Segment, Parallel Line, Perpendicular Line, Perpendicular Bisector, Angle Bisector, and Circle.
- **Snapping**: Points snap to existing points, shape intersections, lines, segments, and circles.
- **Selection and editing**: Click, Shift/Ctrl-click, sweep-select, drag to move, and drag the selection corner handle to scale.
- **Point controls**: Name, color, radius, label position, point visibility, and label visibility.
- **Shape controls**: Stroke color, thickness, dash style, opacity, line cap/join, fill color/opacity, and visibility.
- **Convex polygon tool**: Connect selected points in convex-hull order.
- **Undo**: The last 100 drawing changes are stored as snapshots and restored with `Ctrl+Z`.
- **CeTZ/Typst export**: Copy or download generated Typst code, with an optional dashed grid limited to the visible object bounds.
- **Image export**: Open a preview dialog with a draggable/resizable crop box to choose the canvas region, then copy the image to the clipboard or save it to a chosen folder as PNG or JPG with editable output size, resolution presets, aspect ratio lock, format, JPG quality, and optional grid.
- **CeTZ import**: Paste exported-compatible CeTZ code to rebuild points, shapes, styles, and labels. Imported drawings are automatically centered and scaled down if they would not fit on screen.
- **Auto-merging**: Coincident points and equivalent shapes are merged and referenced objects are remapped after edits.
- **Desktop app**: A native wry shell embeds the compiled web app in a standalone executable with a private `app://` asset protocol.

## Quick start

Prerequisites:

- Rust toolchain with the `wasm32-unknown-unknown` target
- [Trunk](https://trunkrs.dev/)

```bash
rustup target add wasm32-unknown-unknown
cargo install trunk

# Development server with live reload
trunk serve --open

# Production build into dist/
trunk build --release
```

There is no Node.js/npm requirement.

Useful checks:

```bash
cargo check --target wasm32-unknown-unknown
trunk build
```

### Desktop app (wry)

The desktop wrapper in `desktop/` uses [wry](https://github.com/tauri-apps/wry) with a `tao` window. It embeds the production `dist/` output into the executable and serves it from a private `app://` protocol, so the built app runs offline without a local web server.

```bash
# Build web assets and the native desktop executable
./scripts/build-desktop.sh

# Run it (Linux/macOS)
./target/release/cetz_geometry_desktop
```

Or run the steps manually:

```bash
trunk build --release
cargo build --release -p cetz_geometry_desktop
./target/release/cetz_geometry_desktop
```

Desktop prerequisites:

- **Linux**: GTK 3 and WebKitGTK 4.1 development packages, `pkg-config`, and a C compiler. On Debian/Ubuntu:
  ```bash
  sudo apt install libgtk-3-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev pkg-config build-essential
  ```
- **macOS**: Xcode command-line tools; WKWebView is provided by the system.
- **Windows**: MSVC build tools and the WebView2 runtime.

In the desktop app, **Copy Code** uses a clipboard bridge fallback, **Download .typ** saves `cetz-drawing.typ` to `~/Downloads`, and the image export dialog can copy the rendered PNG to the system clipboard or open a native folder picker to save `cetz-drawing.png` / `cetz-drawing.jpg` to the folder you choose. Linux folder dialogs use the desktop portal (`xdg-desktop-portal`). Development builds (`cargo run -p cetz_geometry_desktop`) enable the web inspector; run `trunk build --release` first so `dist/` exists.

## Controls

| Tool | Shortcut | Description |
| --- | --- | --- |
| Add Point | `P` or `1` | Place a point, snapping to existing geometry. |
| Select | `V` or `2` | Select, move, sweep-select, scale, delete, or restyle objects. |
| Draw Line | `L` or `3` | Draw an infinite line through two points. |
| Line Segment | `S` or `4` | Draw a finite segment between two points. |
| Parallel Line | `R` or `5` | Draw a parallel through a point relative to a line/segment. |
| Perpendicular Line | `E` or `6` | Draw a perpendicular through a point relative to a line/segment. |
| Perpendicular Bisector | `B` or `7` | Construct the perpendicular bisector of two points. |
| Angle Bisector | `A` or `8` | Construct the bisector from three points (arm, vertex, arm). |
| Circle | `C` or `9` | Draw a circle from a center point and a point on the circle. |

Global shortcuts:

- `Delete` / `Backspace`: delete selected objects.
- `Escape`: cancel the current construction and clear its selected points.
- `Ctrl+Z` / `Cmd+Z`: undo the last change.

Shortcuts are ignored while typing in an input or textarea.

## Documentation

- [Usage Guide](docs/USAGE.md)
- [Architecture](docs/ARCHITECTURE.md)
- [CeTZ Export & Import Format](docs/CETZ_FORMAT.md)

## Project structure

```text
.
├── index.html                 # Trunk entry page
├── style.css                  # Application and panel styling
├── Cargo.toml                 # Rust/Yew/web-sys dependencies
├── src/
│   ├── main.rs                # Browser entry point
│   ├── lib.rs                 # Crate modules and run()
│   ├── app.rs                 # Yew UI, panels, event handlers, interaction state
│   ├── models.rs              # Point, Shape, Mode, and style data models
│   ├── state.rs               # Selection/undo state and stateful drawing operations
│   ├── geometry.rs            # Resolution, snapping, intersections, bounds, clipping
│   ├── render.rs              # Canvas drawing and overlays
│   ├── export.rs              # CeTZ/Typst code generation
│   ├── cetz_import.rs         # Lenient CeTZ/Typst parser and importer
│   ├── style.rs               # Color, dash, and number formatting utilities
│   └── constants.rs           # Shared interaction/render/export constants
├── desktop/
│   ├── Cargo.toml             # wry + tao desktop package
│   ├── build.rs               # Embeds dist/ assets into the executable
│   └── src/main.rs            # Native window, app:// protocol, IPC file save
├── scripts/
│   └── build-desktop.sh       # Builds web assets and desktop executable
└── docs/
    ├── USAGE.md
    ├── ARCHITECTURE.md
    └── CETZ_FORMAT.md
```
