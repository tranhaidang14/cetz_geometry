//! Yew application shell: UI panels, event handling, and interaction orchestration.

use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    DomRect, HtmlCanvasElement, HtmlInputElement, HtmlSelectElement, KeyboardEvent, PointerEvent,
};
use yew::prelude::*;

use crate::cetz_import::import_cetz;
use crate::constants::*;
use crate::export::generate_cetz_code;
use crate::geometry::*;
use crate::models::{
    DashStyle, LabelPosition, LineCap, LineJoin, LineKind, Mode, Point, Shape, ShapeObj,
};
use crate::render::{SourceRegion, draw_canvas, render_image_data_url};
use crate::state::*;
use crate::style::{format_number, normalize_hex_color, parse_dash_custom};

const IMAGE_EXPORT_MIN_DIMENSION: u32 = 16;
const IMAGE_EXPORT_MAX_DIMENSION: u32 = 8192;
const IMAGE_EXPORT_PREVIEW_MAX_EDGE: u32 = 1600;
const MIN_CROP_FRACTION: f64 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq)]
struct ExportCrop {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl ExportCrop {
    fn full() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        }
    }

    fn is_full(self) -> bool {
        (self.x).abs() < 1e-6
            && (self.y).abs() < 1e-6
            && (self.width - 1.0).abs() < 1e-6
            && (self.height - 1.0).abs() < 1e-6
    }

    fn apply_drag(self, handle: CropHandle, dx: f64, dy: f64) -> Self {
        if handle == CropHandle::Move {
            let x = (self.x + dx).clamp(0.0, 1.0 - self.width);
            let y = (self.y + dy).clamp(0.0, 1.0 - self.height);
            return Self { x, y, ..self };
        }

        let mut left = self.x;
        let mut top = self.y;
        let mut right = self.x + self.width;
        let mut bottom = self.y + self.height;

        if matches!(
            handle,
            CropHandle::West | CropHandle::NorthWest | CropHandle::SouthWest
        ) {
            left = (left + dx).clamp(0.0, right - MIN_CROP_FRACTION);
        }
        if matches!(
            handle,
            CropHandle::East | CropHandle::NorthEast | CropHandle::SouthEast
        ) {
            right = (right + dx).clamp(left + MIN_CROP_FRACTION, 1.0);
        }
        if matches!(
            handle,
            CropHandle::North | CropHandle::NorthWest | CropHandle::NorthEast
        ) {
            top = (top + dy).clamp(0.0, bottom - MIN_CROP_FRACTION);
        }
        if matches!(
            handle,
            CropHandle::South | CropHandle::SouthWest | CropHandle::SouthEast
        ) {
            bottom = (bottom + dy).clamp(top + MIN_CROP_FRACTION, 1.0);
        }

        Self {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CropHandle {
    Move,
    North,
    South,
    East,
    West,
    NorthWest,
    NorthEast,
    SouthWest,
    SouthEast,
}

impl CropHandle {
    fn from_key(key: &str) -> Option<Self> {
        match key {
            "move" => Some(Self::Move),
            "n" => Some(Self::North),
            "s" => Some(Self::South),
            "e" => Some(Self::East),
            "w" => Some(Self::West),
            "nw" => Some(Self::NorthWest),
            "ne" => Some(Self::NorthEast),
            "sw" => Some(Self::SouthWest),
            "se" => Some(Self::SouthEast),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CropDragState {
    handle: CropHandle,
    start_client_x: f64,
    start_client_y: f64,
    layer_width: f64,
    layer_height: f64,
    start_crop: ExportCrop,
}

impl ExportCrop {
    fn to_source_region(self, source_width: f64, source_height: f64) -> SourceRegion {
        SourceRegion {
            x: self.x * source_width,
            y: self.y * source_height,
            width: self.width * source_width,
            height: self.height * source_height,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ImageExportFormat {
    Png,
    Jpg,
}

impl ImageExportFormat {
    fn key(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpg => "jpg",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        match key {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpg),
            _ => None,
        }
    }
}

fn clamp_image_dimension(value: i64) -> u32 {
    value.clamp(
        IMAGE_EXPORT_MIN_DIMENSION as i64,
        IMAGE_EXPORT_MAX_DIMENSION as i64,
    ) as u32
}

fn fit_image_preview(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= max_edge || longest == 0 {
        return (width.max(1), height.max(1));
    }
    let scale = max_edge as f64 / longest as f64;
    (
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    )
}

fn mode_for_shortcut(key: &str) -> Option<Mode> {
    match key {
        "p" | "1" => Some(Mode::AddPoint),
        "v" | "2" => Some(Mode::Select),
        "l" | "3" => Some(Mode::DrawLine(LineKind::Line)),
        "s" | "4" => Some(Mode::DrawLine(LineKind::Segment)),
        "r" | "5" => Some(Mode::ParallelLine),
        "e" | "6" => Some(Mode::PerpendicularLine),
        "b" | "7" => Some(Mode::PerpendicularBisector),
        "a" | "8" => Some(Mode::AngleBisector),
        "c" | "9" => Some(Mode::Circle),
        _ => None,
    }
}

#[derive(Properties, PartialEq)]
pub struct ToolBarProps {
    pub mode: Mode,
    pub on_mode_change: Callback<Mode>,
    pub on_clear: Callback<()>,
}

#[component]
pub fn ToolBar(props: &ToolBarProps) -> Html {
    let select_ref = use_node_ref();

    let select_value = match props.mode {
        Mode::DrawLine(LineKind::Line) => "line",
        Mode::DrawLine(LineKind::Segment) => "segment",
        Mode::ParallelLine => "parallel",
        Mode::PerpendicularLine => "perpendicular",
        Mode::PerpendicularBisector => "perp_bisector",
        Mode::AngleBisector => "angle_bisector",
        Mode::Circle => "circle",
        _ => "",
    };

    // Keep the native select's current value in sync with the active mode.
    {
        let select_ref = select_ref.clone();
        let select_value = select_value.to_string();
        use_effect_with(props.mode, move |_| {
            if let Some(select) = select_ref.cast::<HtmlSelectElement>() {
                select.set_value(&select_value);
            }
        });
    }

    let on_add_point = {
        let on_mode_change = props.on_mode_change.clone();
        Callback::from(move |_| on_mode_change.emit(Mode::AddPoint))
    };

    let on_select = {
        let on_mode_change = props.on_mode_change.clone();
        Callback::from(move |_| on_mode_change.emit(Mode::Select))
    };

    let on_line_tool_change = {
        let on_mode_change = props.on_mode_change.clone();
        Callback::from(move |event: Event| {
            let Some(select) = event.target_dyn_into::<HtmlSelectElement>() else {
                return;
            };
            let next_mode = match select.value().as_str() {
                "line" => Some(Mode::DrawLine(LineKind::Line)),
                "segment" => Some(Mode::DrawLine(LineKind::Segment)),
                "parallel" => Some(Mode::ParallelLine),
                "perpendicular" => Some(Mode::PerpendicularLine),
                "perp_bisector" => Some(Mode::PerpendicularBisector),
                "angle_bisector" => Some(Mode::AngleBisector),
                "circle" => Some(Mode::Circle),
                _ => None,
            };
            if let Some(next_mode) = next_mode {
                on_mode_change.emit(next_mode);
            }
        })
    };

    let on_clear = {
        let on_clear = props.on_clear.clone();
        Callback::from(move |_| on_clear.emit(()))
    };

    let is_line_tool = matches!(
        props.mode,
        Mode::DrawLine(_)
            | Mode::ParallelLine
            | Mode::PerpendicularLine
            | Mode::PerpendicularBisector
            | Mode::AngleBisector
            | Mode::Circle
    );
    let hint = match props.mode {
        Mode::AddPoint => {
            "Click anywhere on the canvas to place a point. Points snap to existing points, shape intersections, lines, segments, and circles."
        }
        Mode::Select => {
            "Click an object to select it. Shift-click or Ctrl-click to toggle selection. Drag on empty space to sweep-select. Drag selected objects to move them, or drag the corner handle to scale the selection. Edit names and styles in the right panel. Press Delete or Backspace to remove selected objects, or Ctrl+Z to undo."
        }
        Mode::DrawLine(LineKind::Line) => {
            "Click two points to draw an infinite line through them. Click empty space to create a point."
        }
        Mode::DrawLine(LineKind::Segment) => {
            "Click two points to draw a line segment between them. Click empty space to create a point."
        }
        Mode::ParallelLine => {
            "Select a line or line segment and a point to draw a line parallel to it through the point. Click empty space to create a point."
        }
        Mode::PerpendicularLine => {
            "Select a line or line segment and a point to draw a line perpendicular to it through the point. Click empty space to create a point."
        }
        Mode::PerpendicularBisector => {
            "Click two points to construct their perpendicular bisector."
        }
        Mode::AngleBisector => {
            "Click three points: the first point on one arm, the vertex, and the second point on the other arm."
        }
        Mode::Circle => {
            "Click the circle's center and then a point on the circle. Click empty space to create a point."
        }
    };

    html! {
        <aside class="toolbar" aria-label="Geometry tools">
            <h1 class="toolbar-title">{"Cetz Geometry"}</h1>
            <div class="toolbar-label">{"Tools"}</div>
            <button
                type="button"
                class={classes!("tool-button", (props.mode == Mode::AddPoint).then_some("active"))}
                title="Add Point (P or 1)"
                onclick={on_add_point}
            >
                <span>{"Add Point"}</span>
                <kbd class="shortcut">{"P"}</kbd>
            </button>
            <button
                type="button"
                class={classes!("tool-button", (props.mode == Mode::Select).then_some("active"))}
                title="Select (V or 2)"
                onclick={on_select}
            >
                <span>{"Select"}</span>
                <kbd class="shortcut">{"V"}</kbd>
            </button>
            <select
                ref={select_ref}
                class={classes!("mode-select", is_line_tool.then_some("active"))}
                aria-label="Drawing and construction tools"
                onchange={on_line_tool_change}
            >
                <option value="" disabled=true>
                    {"Draw / Construct"}
                </option>
                <option value="line" title="Shortcut: L or 3">{"Draw Line (L)"}</option>
                <option value="segment" title="Shortcut: S or 4">{"Line Segment (S)"}</option>
                <option value="parallel" title="Shortcut: R or 5">{"Parallel Line (R)"}</option>
                <option value="perpendicular" title="Shortcut: E or 6">{"Perpendicular Line (E)"}</option>
                <option value="perp_bisector" title="Shortcut: B or 7">{"Perpendicular Bisector (B)"}</option>
                <option value="angle_bisector" title="Shortcut: A or 8">{"Angle Bisector (A)"}</option>
                <option value="circle" title="Shortcut: C or 9">{"Circle (Center, Point) (C)"}</option>
            </select>
            <p class="toolbar-hint">{hint}</p>
            <p class="shortcut-hint">
                {"Keys: P Add Point · V Select · L Line · S Segment · R Parallel · E Perpendicular · B Perp. Bisector · A Angle Bisector · C Circle · 1–9 switch tools"}
            </p>
            <button type="button" class="tool-button clear-button" onclick={on_clear}>
                {"Clear Canvas"}
            </button>
        </aside>
    }
}

#[component]
pub fn App() -> Html {
    let canvas_ref = use_node_ref();
    let image_export_layer_ref = use_node_ref();
    let points = use_state(Vec::<Option<Point>>::new);
    let shapes = use_state(Vec::<Option<ShapeObj>>::new);
    let mode = use_state(|| Mode::AddPoint);
    let pending = use_state(Pending::default);
    let selection = use_state(Selection::default);
    let selection_drag_last = use_state(|| None::<(f32, f32)>);
    let scale_drag = use_state(|| None::<ScaleDragState>);
    let sweep = use_state(|| None::<SweepState>);
    let drag_undo_recorded = use_state(|| false);
    let cursor = use_state(|| None::<(f32, f32)>);
    let resize_tick = use_state(|| 0_u32);
    let undo_stack = use_state(Vec::<Snapshot>::new);
    let copy_feedback = use_state(|| false);
    let export_grid = use_state(|| false);
    let image_export_open = use_state(|| false);
    let image_export_width = use_state(|| 0_u32);
    let image_export_height = use_state(|| 0_u32);
    let image_export_lock_aspect = use_state(|| true);
    let image_export_aspect_ratio = use_state(|| 0.0_f64);
    let image_export_format = use_state(|| ImageExportFormat::Png);
    let image_export_quality = use_state(|| 92_u32);
    let image_export_grid = use_state(|| false);
    let image_export_error = use_state(|| None::<String>);
    let image_export_notice = use_state(|| None::<String>);
    let image_export_crop = use_state(ExportCrop::full);
    let image_export_crop_drag = use_state(|| None::<CropDragState>);
    let import_code = use_state(String::new);
    let import_status = use_state(|| None::<(bool, String)>);

    // Redraw when the window changes size.
    {
        let resize_tick = resize_tick.clone();
        use_effect_with((), move |_| {
            let window = web_sys::window().expect("a browser window should exist");
            let on_resize = Closure::<dyn FnMut()>::new(move || {
                resize_tick.set((*resize_tick).wrapping_add(1));
            });
            let _ = window
                .add_event_listener_with_callback("resize", on_resize.as_ref().unchecked_ref());

            move || {
                let _ = window.remove_event_listener_with_callback(
                    "resize",
                    on_resize.as_ref().unchecked_ref(),
                );
            }
        });
    }

    // Update image export feedback when clipboard or folder-save actions finish.
    {
        let image_export_error = image_export_error.clone();
        let image_export_notice = image_export_notice.clone();
        use_effect_with((), move |_| {
            let window = web_sys::window().expect("a browser window should exist");
            let on_result = Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
                let Some(body) = web_sys::window()
                    .and_then(|window| window.document())
                    .and_then(|document| document.body())
                else {
                    return;
                };
                let status = body
                    .get_attribute("data-image-export-status")
                    .unwrap_or_default();
                let _ = body.remove_attribute("data-image-export-status");
                match status.as_str() {
                    "copied" => {
                        image_export_error.set(None);
                        image_export_notice.set(Some("Image copied to clipboard.".to_string()));
                    }
                    "copy-error" => {
                        image_export_notice.set(None);
                        image_export_error.set(Some(
                            "Could not copy the image to the clipboard.".to_string(),
                        ));
                    }
                    "copy-unsupported" => {
                        image_export_notice.set(None);
                        image_export_error.set(Some(
                            "Image clipboard copy is not supported by this environment."
                                .to_string(),
                        ));
                    }
                    "saved" => {
                        image_export_error.set(None);
                        image_export_notice
                            .set(Some("Image saved to the selected folder.".to_string()));
                    }
                    "downloaded" => {
                        image_export_error.set(None);
                        image_export_notice.set(Some("Image download started.".to_string()));
                    }
                    "cancelled" => {
                        image_export_error.set(None);
                        image_export_notice.set(Some("Save cancelled.".to_string()));
                    }
                    "save-error" => {
                        image_export_notice.set(None);
                        image_export_error.set(Some(
                            "Could not save the image to the selected folder.".to_string(),
                        ));
                    }
                    _ => {}
                }
            });
            let _ = window.add_event_listener_with_callback(
                "cetz-image-export-result",
                on_result.as_ref().unchecked_ref(),
            );

            move || {
                let _ = window.remove_event_listener_with_callback(
                    "cetz-image-export-result",
                    on_result.as_ref().unchecked_ref(),
                );
            }
        });
    }

    let on_mode_change = {
        let mode = mode.clone();
        let pending = pending.clone();
        let selection = selection.clone();
        let selection_drag_last = selection_drag_last.clone();
        let scale_drag = scale_drag.clone();
        let sweep = sweep.clone();
        let drag_undo_recorded = drag_undo_recorded.clone();
        let cursor = cursor.clone();
        Callback::from(move |next_mode: Mode| {
            mode.set(next_mode);
            pending.set(Pending::default());
            selection.set(Selection::default());
            selection_drag_last.set(None);
            scale_drag.set(None);
            sweep.set(None);
            drag_undo_recorded.set(false);
            cursor.set(None);
        })
    };

    // Delete selected objects with Delete or Backspace, cancel constructions with Escape,
    // undo with Ctrl+Z, and switch tools with shortcuts.
    {
        let selection = selection.clone();
        let points = points.clone();
        let shapes = shapes.clone();
        let undo_stack = undo_stack.clone();
        let pending = pending.clone();
        let selection_drag_last = selection_drag_last.clone();
        let scale_drag = scale_drag.clone();
        let sweep = sweep.clone();
        let drag_undo_recorded = drag_undo_recorded.clone();
        let cursor = cursor.clone();
        let mode = mode.clone();
        let on_mode_change = on_mode_change.clone();
        let image_export_open = image_export_open.clone();
        use_effect_with((), move |_| {
            let window = web_sys::window().expect("a browser window should exist");
            let on_keydown =
                Closure::<dyn FnMut(KeyboardEvent)>::new(move |event: KeyboardEvent| {
                    if *image_export_open {
                        if event.key() == "Escape" {
                            event.prevent_default();
                            image_export_open.set(false);
                        }
                        return;
                    }
                    let target_tag = event
                        .target()
                        .and_then(|target| target.dyn_ref::<web_sys::Element>().cloned())
                        .map(|element| element.tag_name())
                        .unwrap_or_default();
                    if matches!(target_tag.as_str(), "INPUT" | "TEXTAREA") {
                        return;
                    }
                    let target_is_select = target_tag == "SELECT";
                    let key = event.key();
                    let has_pending_construction =
                        pending.points.iter().any(|point| point.is_some())
                            || pending.shape.is_some();
                    if !target_is_select && key == "Escape" && has_pending_construction {
                        event.prevent_default();
                        pending.set(Pending::default());
                        cursor.set(None);
                        selection_drag_last.set(None);
                        scale_drag.set(None);
                        sweep.set(None);
                        drag_undo_recorded.set(false);
                    } else if !target_is_select
                        && (event.ctrl_key() || event.meta_key())
                        && !event.shift_key()
                        && key.eq_ignore_ascii_case("z")
                    {
                        event.prevent_default();
                        undo_last(
                            &undo_stack,
                            &points,
                            &shapes,
                            &selection,
                            &pending,
                            &selection_drag_last,
                            &scale_drag,
                            &sweep,
                            &drag_undo_recorded,
                            &cursor,
                        );
                    } else if !target_is_select
                        && matches!(key.as_str(), "Delete" | "Backspace")
                        && !selection.is_empty()
                    {
                        event.prevent_default();
                        delete_selection(&selection, &points, &shapes, &undo_stack);
                    } else if !event.ctrl_key() && !event.meta_key() && !event.alt_key() {
                        if let Some(next_mode) = mode_for_shortcut(&key.to_ascii_lowercase()) {
                            if *mode != next_mode {
                                event.prevent_default();
                                on_mode_change.emit(next_mode);
                            }
                        }
                    }
                });
            let _ = window
                .add_event_listener_with_callback("keydown", on_keydown.as_ref().unchecked_ref());

            move || {
                let _ = window.remove_event_listener_with_callback(
                    "keydown",
                    on_keydown.as_ref().unchecked_ref(),
                );
            }
        });
    }

    // Repaint the canvas whenever any visible state changes.
    {
        let canvas_ref = canvas_ref.clone();
        let dependencies = (
            (*points).clone(),
            (*shapes).clone(),
            *mode,
            *pending,
            *cursor,
            (*selection).clone(),
            *sweep,
            *resize_tick,
        );
        use_effect_with(dependencies, move |deps| {
            if let Some(canvas) = canvas_ref.cast::<HtmlCanvasElement>() {
                draw_canvas(
                    &canvas, &deps.0, &deps.1, deps.2, deps.3, deps.4, &deps.5, deps.6,
                );
            }
            || ()
        });
    }

    let on_clear = {
        let points = points.clone();
        let shapes = shapes.clone();
        let pending = pending.clone();
        let selection = selection.clone();
        let selection_drag_last = selection_drag_last.clone();
        let scale_drag = scale_drag.clone();
        let sweep = sweep.clone();
        let drag_undo_recorded = drag_undo_recorded.clone();
        let cursor = cursor.clone();
        let undo_stack = undo_stack.clone();
        Callback::from(move |_| {
            let has_objects = points.iter().any(|point| point.is_some())
                || shapes.iter().any(|shape| shape.is_some());
            if has_objects {
                push_undo_snapshot(&undo_stack, &points, &shapes);
            }
            points.set(Vec::new());
            shapes.set(Vec::new());
            pending.set(Pending::default());
            selection.set(Selection::default());
            selection_drag_last.set(None);
            scale_drag.set(None);
            sweep.set(None);
            drag_undo_recorded.set(false);
            cursor.set(None);
        })
    };

    let on_style_change = {
        let points = points.clone();
        let shapes = shapes.clone();
        let selection = selection.clone();
        let undo_stack = undo_stack.clone();
        Callback::from(move |event: Event| {
            let Some(target) = event.target() else {
                return;
            };
            let Some(element) = target.dyn_ref::<web_sys::Element>() else {
                return;
            };
            let Some(field) = element.get_attribute("data-field") else {
                return;
            };
            let value = if let Some(input) = target.dyn_ref::<HtmlInputElement>() {
                if input.type_() == "checkbox" {
                    if input.checked() {
                        "true".to_string()
                    } else {
                        "false".to_string()
                    }
                } else {
                    input.value()
                }
            } else if let Some(select) = target.dyn_ref::<HtmlSelectElement>() {
                select.value()
            } else {
                return;
            };

            let current_selection = (*selection).clone();
            let mut next_points = (*points).clone();
            let mut next_shapes = (*shapes).clone();

            match field.as_str() {
                "point.name" => {
                    if current_selection.points.len() == 1 {
                        if let Some(index) = current_selection.points.iter().next().copied() {
                            if let Some(Some(point)) = next_points.get_mut(index) {
                                point.name = value;
                            }
                        }
                    }
                }
                "point.color" => {
                    let color = normalize_hex_color(&value);
                    for &index in &current_selection.points {
                        if let Some(Some(point)) = next_points.get_mut(index) {
                            point.style.color = color.clone();
                        }
                    }
                }
                "point.radius" => {
                    if let Ok(radius) = value.parse::<f64>() {
                        let radius = radius.clamp(1.0, 32.0);
                        for &index in &current_selection.points {
                            if let Some(Some(point)) = next_points.get_mut(index) {
                                point.style.radius = radius;
                            }
                        }
                    }
                }
                "point.label_position" => {
                    if let Some(position) = LabelPosition::from_key(&value) {
                        for &index in &current_selection.points {
                            if let Some(Some(point)) = next_points.get_mut(index) {
                                point.style.label_position = position;
                            }
                        }
                    }
                }
                "point.show_point" => {
                    let show = value == "true";
                    for &index in &current_selection.points {
                        if let Some(Some(point)) = next_points.get_mut(index) {
                            point.style.show_point = show;
                        }
                    }
                }
                "point.show_label" => {
                    let show = value == "true";
                    for &index in &current_selection.points {
                        if let Some(Some(point)) = next_points.get_mut(index) {
                            point.style.show_label = show;
                        }
                    }
                }
                "shape.name" => {
                    if current_selection.shapes.len() == 1 {
                        if let Some(index) = current_selection.shapes.iter().next().copied() {
                            if let Some(Some(shape)) = next_shapes.get_mut(index) {
                                shape.name = value;
                            }
                        }
                    }
                }
                "shape.stroke" => {
                    let color = normalize_hex_color(&value);
                    for &index in &current_selection.shapes {
                        if let Some(Some(shape)) = next_shapes.get_mut(index) {
                            shape.style.stroke = color.clone();
                        }
                    }
                }
                "shape.thickness" => {
                    if let Ok(thickness) = value.parse::<f64>() {
                        let thickness = thickness.clamp(0.5, 32.0);
                        for &index in &current_selection.shapes {
                            if let Some(Some(shape)) = next_shapes.get_mut(index) {
                                shape.style.thickness = thickness;
                            }
                        }
                    }
                }
                "shape.dash" => {
                    let dash = match value.as_str() {
                        "solid" => Some(DashStyle::Solid),
                        "dashed" => Some(DashStyle::Dashed),
                        "dotted" => Some(DashStyle::Dotted),
                        "dash-dotted" => Some(DashStyle::DashDotted),
                        "custom" => Some(DashStyle::Custom(vec![8.0, 4.0])),
                        _ => None,
                    };
                    if let Some(dash) = dash {
                        for &index in &current_selection.shapes {
                            if let Some(Some(shape)) = next_shapes.get_mut(index) {
                                shape.style.dash = dash.clone();
                            }
                        }
                    }
                }
                "shape.dash_custom" => {
                    if let Some(values) = parse_dash_custom(&value) {
                        for &index in &current_selection.shapes {
                            if let Some(Some(shape)) = next_shapes.get_mut(index) {
                                shape.style.dash = DashStyle::Custom(values.clone());
                            }
                        }
                    }
                }
                "shape.opacity" => {
                    if let Ok(opacity) = value.parse::<f64>() {
                        let opacity = (opacity / 100.0).clamp(0.0, 1.0);
                        for &index in &current_selection.shapes {
                            if let Some(Some(shape)) = next_shapes.get_mut(index) {
                                shape.style.opacity = opacity;
                            }
                        }
                    }
                }
                "shape.cap" => {
                    let cap = match value.as_str() {
                        "butt" => Some(LineCap::Butt),
                        "round" => Some(LineCap::Round),
                        "square" => Some(LineCap::Square),
                        _ => None,
                    };
                    if let Some(cap) = cap {
                        for &index in &current_selection.shapes {
                            if let Some(Some(shape)) = next_shapes.get_mut(index) {
                                shape.style.cap = cap;
                            }
                        }
                    }
                }
                "shape.join" => {
                    let join = match value.as_str() {
                        "miter" => Some(LineJoin::Miter),
                        "round" => Some(LineJoin::Round),
                        "bevel" => Some(LineJoin::Bevel),
                        _ => None,
                    };
                    if let Some(join) = join {
                        for &index in &current_selection.shapes {
                            if let Some(Some(shape)) = next_shapes.get_mut(index) {
                                shape.style.join = join;
                            }
                        }
                    }
                }
                "shape.fill_enabled" => {
                    let enabled = value == "true";
                    for &index in &current_selection.shapes {
                        if let Some(Some(shape)) = next_shapes.get_mut(index) {
                            if enabled {
                                if shape.style.fill.is_none() {
                                    shape.style.fill = Some("#3b82f6".to_string());
                                }
                            } else {
                                shape.style.fill = None;
                            }
                        }
                    }
                }
                "shape.fill" => {
                    let color = normalize_hex_color(&value);
                    for &index in &current_selection.shapes {
                        if let Some(Some(shape)) = next_shapes.get_mut(index) {
                            shape.style.fill = Some(color.clone());
                        }
                    }
                }
                "shape.fill_opacity" => {
                    if let Ok(opacity) = value.parse::<f64>() {
                        let opacity = (opacity / 100.0).clamp(0.0, 1.0);
                        for &index in &current_selection.shapes {
                            if let Some(Some(shape)) = next_shapes.get_mut(index) {
                                shape.style.fill_opacity = opacity;
                            }
                        }
                    }
                }
                "shape.show_shape" => {
                    let show = value == "true";
                    for &index in &current_selection.shapes {
                        if let Some(Some(shape)) = next_shapes.get_mut(index) {
                            shape.style.show_shape = show;
                        }
                    }
                }
                _ => {}
            }

            if next_points != *points || next_shapes != *shapes {
                push_undo_snapshot(&undo_stack, &points, &shapes);
                points.set(next_points);
                shapes.set(next_shapes);
            }
        })
    };

    let on_make_convex_polygon = {
        let points = points.clone();
        let shapes = shapes.clone();
        let selection = selection.clone();
        let undo_stack = undo_stack.clone();
        Callback::from(move |_| {
            let current_selection = (*selection).clone();
            let hull = convex_hull_indices(&points, &current_selection.points);
            if hull.len() < 3 {
                return;
            }

            let mut next_shapes = (*shapes).clone();
            let mut added = Vec::new();
            for index in 0..hull.len() {
                let a = hull[index];
                let b = hull[(index + 1) % hull.len()];
                let already_exists = next_shapes.iter().any(|slot| match slot {
                    Some(ShapeObj {
                        shape: Shape::Segment { a: x, b: y },
                        ..
                    }) => (*x == a && *y == b) || (*x == b && *y == a),
                    _ => false,
                });
                if !already_exists {
                    added.push(Shape::Segment { a, b });
                }
            }

            if added.is_empty() {
                return;
            }

            push_undo_snapshot(&undo_stack, &points, &shapes);
            for shape in added {
                next_shapes.push(Some(ShapeObj::new(shape)));
            }
            shapes.set(next_shapes);
        })
    };

    let on_pointer_down = {
        let canvas_ref = canvas_ref.clone();
        let points = points.clone();
        let shapes = shapes.clone();
        let mode = mode.clone();
        let pending = pending.clone();
        let selection = selection.clone();
        let selection_drag_last = selection_drag_last.clone();
        let scale_drag = scale_drag.clone();
        let sweep = sweep.clone();
        let drag_undo_recorded = drag_undo_recorded.clone();
        let cursor = cursor.clone();
        let undo_stack = undo_stack.clone();
        Callback::from(move |event: PointerEvent| {
            if event.button() != 0 {
                return;
            }
            let Some(canvas) = canvas_ref.cast::<HtmlCanvasElement>() else {
                return;
            };
            event.prevent_default();
            if let Some(active) = web_sys::window()
                .and_then(|window| window.document())
                .and_then(|document| document.active_element())
                .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
            {
                let _ = active.blur();
            }
            let (x, y) = pointer_pos(&canvas, &event);

            let undo_stack_before = (*undo_stack).clone();
            let points_before = (*points).clone();
            let shapes_before = (*shapes).clone();
            push_undo_snapshot(&undo_stack, &points, &shapes);

            match *mode {
                Mode::AddPoint => {
                    if find_point(&points, x, y, POINT_HIT_RADIUS).is_none() {
                        let (snap_x, snap_y) = add_point_snap_target(&points, &shapes, x, y)
                            .unwrap_or((x as f64, y as f64));
                        add_point(&points, snap_x as f32, snap_y as f32);
                    }
                }
                Mode::Select => {
                    let modifier = event.shift_key() || event.ctrl_key() || event.meta_key();

                    if let Some(point_index) = find_point(&points, x, y, POINT_HIT_RADIUS) {
                        let mut next = (*selection).clone();
                        if modifier {
                            if !next.points.remove(&point_index) {
                                next.points.insert(point_index);
                            }
                            selection.set(next);
                        } else {
                            if !next.points.contains(&point_index) {
                                next = Selection::default();
                                next.points.insert(point_index);
                                selection.set(next);
                            }
                            selection_drag_last.set(Some((x, y)));
                            drag_undo_recorded.set(false);
                            let _ = canvas.set_pointer_capture(event.pointer_id());
                        }
                    } else if let Some(box_bounds) = selection_box(&points, &shapes, &selection)
                        .filter(|box_bounds| {
                            let dx = x - box_bounds.handle.0;
                            let dy = y - box_bounds.handle.1;
                            dx * dx + dy * dy <= SCALE_HANDLE_HIT_RADIUS * SCALE_HANDLE_HIT_RADIUS
                        })
                    {
                        let affected = affected_selected_points(&selection, &shapes);
                        let original_points = affected
                            .into_iter()
                            .filter_map(|index| {
                                let point = points.get(index)?.as_ref()?;
                                Some((index, point.x, point.y))
                            })
                            .collect();
                        let dx = x - box_bounds.center.0;
                        let dy = y - box_bounds.center.1;
                        let start_distance = (dx * dx + dy * dy).sqrt();
                        if start_distance > 1e-3 {
                            scale_drag.set(Some(ScaleDragState {
                                center: box_bounds.center,
                                start_distance,
                                original_points,
                            }));
                            selection_drag_last.set(None);
                            sweep.set(None);
                            drag_undo_recorded.set(false);
                            let _ = canvas.set_pointer_capture(event.pointer_id());
                        }
                    } else if let Some(shape_index) =
                        find_shape(&shapes, &points, x as f64, y as f64, SHAPE_HIT_RADIUS)
                    {
                        let mut next = (*selection).clone();
                        if modifier {
                            if !next.shapes.remove(&shape_index) {
                                next.shapes.insert(shape_index);
                            }
                            selection.set(next);
                        } else {
                            if !next.shapes.contains(&shape_index) {
                                next = Selection::default();
                                next.shapes.insert(shape_index);
                                selection.set(next);
                            }
                            selection_drag_last.set(Some((x, y)));
                            drag_undo_recorded.set(false);
                            let _ = canvas.set_pointer_capture(event.pointer_id());
                        }
                    } else {
                        if !modifier {
                            selection.set(Selection::default());
                        }
                        sweep.set(Some(SweepState {
                            start: (x, y),
                            current: (x, y),
                            additive: modifier,
                        }));
                        let _ = canvas.set_pointer_capture(event.pointer_id());
                    }
                }
                Mode::DrawLine(kind) => {
                    let mut current = *pending;
                    let index = pick_or_create_point(&points, &shapes, x, y);

                    match current.points[0] {
                        None => {
                            current.points[0] = Some(index);
                            pending.set(current);
                            cursor.set(Some((x, y)));
                        }
                        Some(first) if first == index => {
                            pending.set(Pending::default());
                            cursor.set(None);
                        }
                        Some(first) => {
                            let shape = match kind {
                                LineKind::Line => Shape::Line { a: first, b: index },
                                LineKind::Segment => Shape::Segment { a: first, b: index },
                            };
                            push_shape(&shapes, shape);
                            pending.set(Pending::default());
                            cursor.set(None);
                        }
                    }
                }
                Mode::PerpendicularBisector => {
                    let mut current = *pending;
                    let index = pick_or_create_point(&points, &shapes, x, y);

                    match current.points[0] {
                        None => {
                            current.points[0] = Some(index);
                            pending.set(current);
                            cursor.set(Some((x, y)));
                        }
                        Some(first) if first == index => {
                            pending.set(Pending::default());
                            cursor.set(None);
                        }
                        Some(first) => {
                            push_shape(
                                &shapes,
                                Shape::PerpendicularBisector { a: first, b: index },
                            );
                            pending.set(Pending::default());
                            cursor.set(None);
                        }
                    }
                }
                Mode::Circle => {
                    let mut current = *pending;
                    let index = pick_or_create_point(&points, &shapes, x, y);

                    match current.points[0] {
                        None => {
                            current.points[0] = Some(index);
                            pending.set(current);
                            cursor.set(Some((x, y)));
                        }
                        Some(first) if first == index => {
                            pending.set(Pending::default());
                            cursor.set(None);
                        }
                        Some(first) => {
                            push_shape(
                                &shapes,
                                Shape::Circle {
                                    center: first,
                                    through: index,
                                },
                            );
                            pending.set(Pending::default());
                            cursor.set(None);
                        }
                    }
                }
                Mode::AngleBisector => {
                    let mut current = *pending;
                    let index = pick_or_create_point(&points, &shapes, x, y);

                    if current.points[0].is_none() {
                        current.points[0] = Some(index);
                        pending.set(current);
                    } else if current.points[1].is_none() {
                        if current.points[0] != Some(index) {
                            current.points[1] = Some(index);
                            pending.set(current);
                        }
                    } else if current.points[2].is_none()
                        && current.points[0] != Some(index)
                        && current.points[1] != Some(index)
                    {
                        current.points[2] = Some(index);
                        let a = current.points[0].expect("first angle point is selected");
                        let vertex = current.points[1].expect("angle vertex is selected");
                        push_shape(
                            &shapes,
                            Shape::AngleBisector {
                                a,
                                vertex,
                                b: index,
                            },
                        );
                        pending.set(Pending::default());
                    }
                }
                Mode::ParallelLine | Mode::PerpendicularLine => {
                    let mut current = *pending;
                    let is_parallel = *mode == Mode::ParallelLine;
                    let has_point = current.points[0].is_some();
                    let has_shape = current.shape.is_some();

                    if !has_point && !has_shape {
                        if let Some(index) = find_point(&points, x, y, POINT_HIT_RADIUS) {
                            current.points[0] = Some(index);
                            pending.set(current);
                            cursor.set(Some((x, y)));
                        } else if let Some(index) =
                            find_line_shape(&shapes, &points, x as f64, y as f64, SHAPE_HIT_RADIUS)
                        {
                            current.shape = Some(index);
                            pending.set(current);
                            cursor.set(Some((x, y)));
                        } else {
                            let index = pick_or_create_point(&points, &shapes, x, y);
                            current.points[0] = Some(index);
                            pending.set(current);
                            cursor.set(Some((x, y)));
                        }
                    } else if has_point && !has_shape {
                        if let Some(reference) =
                            find_line_shape(&shapes, &points, x as f64, y as f64, SHAPE_HIT_RADIUS)
                        {
                            let point = current.points[0].expect("selected point exists");
                            let shape = if is_parallel {
                                Shape::Parallel { point, reference }
                            } else {
                                Shape::Perpendicular { point, reference }
                            };
                            push_shape(&shapes, shape);
                            pending.set(Pending::default());
                            cursor.set(None);
                        } else if let Some(index) = find_point(&points, x, y, POINT_HIT_RADIUS) {
                            current.points[0] = Some(index);
                            pending.set(current);
                        }
                    } else if has_shape && !has_point {
                        let index = pick_or_create_point(&points, &shapes, x, y);
                        let reference = current.shape.expect("selected shape exists");
                        let shape = if is_parallel {
                            Shape::Parallel {
                                point: index,
                                reference,
                            }
                        } else {
                            Shape::Perpendicular {
                                point: index,
                                reference,
                            }
                        };
                        push_shape(&shapes, shape);
                        pending.set(Pending::default());
                        cursor.set(None);
                    }
                }
            }

            // Selection and mode changes alone do not create an undo step.
            if *points == points_before && *shapes == shapes_before {
                undo_stack.set(undo_stack_before);
            } else {
                merge_overlaps(&points, &shapes, &selection, &pending);
            }
        })
    };

    let on_pointer_move = {
        let canvas_ref = canvas_ref.clone();
        let points = points.clone();
        let shapes = shapes.clone();
        let mode = mode.clone();
        let drag_undo_recorded = drag_undo_recorded.clone();
        let pending = pending.clone();
        let selection = selection.clone();
        let selection_drag_last = selection_drag_last.clone();
        let scale_drag = scale_drag.clone();
        let sweep = sweep.clone();
        let cursor = cursor.clone();
        let undo_stack = undo_stack.clone();
        Callback::from(move |event: PointerEvent| {
            let Some(canvas) = canvas_ref.cast::<HtmlCanvasElement>() else {
                return;
            };
            let (x, y) = pointer_pos(&canvas, &event);

            if *mode == Mode::Select && scale_drag.is_none() {
                let over_handle = find_point(&points, x, y, POINT_HIT_RADIUS).is_none()
                    && selection_box(&points, &shapes, &selection).is_some_and(|selection_box| {
                        let dx = x - selection_box.handle.0;
                        let dy = y - selection_box.handle.1;
                        dx * dx + dy * dy <= SCALE_HANDLE_HIT_RADIUS * SCALE_HANDLE_HIT_RADIUS
                    });
                if let Some(html_element) = canvas.dyn_ref::<web_sys::HtmlElement>() {
                    let _ = html_element.style().set_property(
                        "cursor",
                        if over_handle {
                            "nwse-resize"
                        } else {
                            "default"
                        },
                    );
                }
            } else if *mode != Mode::Select {
                if let Some(html_element) = canvas.dyn_ref::<web_sys::HtmlElement>() {
                    let _ = html_element.style().set_property("cursor", "crosshair");
                }
            }

            match *mode {
                Mode::Select => {
                    if let Some(current_scale) = &*scale_drag {
                        let dx = x - current_scale.center.0;
                        let dy = y - current_scale.center.1;
                        let distance = (dx * dx + dy * dy).sqrt();
                        let factor = (distance / current_scale.start_distance)
                            .clamp(MIN_SCALE_FACTOR, MAX_SCALE_FACTOR);
                        let mut next_points = (*points).clone();
                        let mut changed = false;
                        for &(index, original_x, original_y) in &current_scale.original_points {
                            if let Some(Some(point)) = next_points.get_mut(index) {
                                let next_x = current_scale.center.0
                                    + (original_x - current_scale.center.0) * factor;
                                let next_y = current_scale.center.1
                                    + (original_y - current_scale.center.1) * factor;
                                if point.x != next_x || point.y != next_y {
                                    point.x = next_x;
                                    point.y = next_y;
                                    changed = true;
                                }
                            }
                        }
                        if changed {
                            if !*drag_undo_recorded {
                                push_undo_snapshot(&undo_stack, &points, &shapes);
                                drag_undo_recorded.set(true);
                            }
                            points.set(next_points);
                        }
                    } else if let Some(last) = *selection_drag_last {
                        let dx = x - last.0;
                        let dy = y - last.1;
                        if dx != 0.0 || dy != 0.0 {
                            if !*drag_undo_recorded {
                                push_undo_snapshot(&undo_stack, &points, &shapes);
                                drag_undo_recorded.set(true);
                            }
                            let affected = affected_selected_points(&selection, &shapes);
                            let mut next_points = (*points).clone();
                            for index in affected {
                                if let Some(Some(point)) = next_points.get_mut(index) {
                                    point._move(dx, dy);
                                }
                            }
                            points.set(next_points);
                            selection_drag_last.set(Some((x, y)));
                        }
                    } else if let Some(mut current_sweep) = *sweep {
                        current_sweep.current = (x, y);
                        sweep.set(Some(current_sweep));
                    }
                }
                Mode::AddPoint => {
                    cursor.set(Some((x, y)));
                }
                Mode::DrawLine(_) | Mode::PerpendicularBisector | Mode::Circle => {
                    if pending.points[0].is_some() {
                        cursor.set(Some(snap_cursor_to_point(&points, &shapes, x, y)));
                    }
                }
                Mode::ParallelLine | Mode::PerpendicularLine => {
                    if pending.shape.is_some() {
                        cursor.set(Some(snap_cursor_to_point(&points, &shapes, x, y)));
                    } else if pending.points[0].is_some() {
                        cursor.set(Some((x, y)));
                    }
                }
                Mode::AngleBisector => {}
            }
        })
    };

    let on_pointer_up = {
        let canvas_ref = canvas_ref.clone();
        let points = points.clone();
        let shapes = shapes.clone();
        let pending = pending.clone();
        let selection = selection.clone();
        let selection_drag_last = selection_drag_last.clone();
        let scale_drag = scale_drag.clone();
        let sweep = sweep.clone();
        let drag_undo_recorded = drag_undo_recorded.clone();
        Callback::from(move |event: PointerEvent| {
            let had_scale = scale_drag.is_some();
            let had_action = selection_drag_last.is_some() || had_scale || sweep.is_some();
            if had_action {
                if let Some(canvas) = canvas_ref.cast::<HtmlCanvasElement>() {
                    let _ = canvas.release_pointer_capture(event.pointer_id());
                }
            }
            drag_undo_recorded.set(false);
            selection_drag_last.set(None);
            scale_drag.set(None);

            if let Some(current_sweep) = *sweep {
                sweep.set(None);
                let min_x = current_sweep.start.0.min(current_sweep.current.0);
                let max_x = current_sweep.start.0.max(current_sweep.current.0);
                let min_y = current_sweep.start.1.min(current_sweep.current.1);
                let max_y = current_sweep.start.1.max(current_sweep.current.1);

                if (max_x - min_x) >= SWEEP_MIN_SIZE || (max_y - min_y) >= SWEEP_MIN_SIZE {
                    let found = select_in_rect(
                        &points,
                        &shapes,
                        min_x as f64,
                        min_y as f64,
                        max_x as f64,
                        max_y as f64,
                    );
                    if current_sweep.additive {
                        let mut next = (*selection).clone();
                        next.points.extend(found.points);
                        next.shapes.extend(found.shapes);
                        selection.set(next);
                    } else {
                        selection.set(found);
                    }
                }
            }

            // Scaling should preserve the drawing's topology, so skip point
            // merging after a scale drag even when the result gets very small.
            if !had_scale {
                merge_overlaps(&points, &shapes, &selection, &pending);
            }
        })
    };

    let (viewport_width, viewport_height) = web_sys::window()
        .map(|window| {
            (
                window
                    .inner_width()
                    .ok()
                    .and_then(|value| value.as_f64())
                    .unwrap_or(1024.0),
                window
                    .inner_height()
                    .ok()
                    .and_then(|value| value.as_f64())
                    .unwrap_or(768.0),
            )
        })
        .unwrap_or((1024.0, 768.0));
    let export_code = generate_cetz_code(
        &points,
        &shapes,
        viewport_width,
        viewport_height,
        *export_grid,
    );
    let viewport_export_width = clamp_image_dimension(viewport_width.round() as i64);
    let viewport_export_height = clamp_image_dimension(viewport_height.round() as i64);

    let on_open_image_export = {
        let image_export_open = image_export_open.clone();
        let image_export_width = image_export_width.clone();
        let image_export_height = image_export_height.clone();
        let image_export_aspect_ratio = image_export_aspect_ratio.clone();
        let image_export_error = image_export_error.clone();
        let image_export_notice = image_export_notice.clone();
        let image_export_crop_drag = image_export_crop_drag.clone();
        Callback::from(move |_| {
            if *image_export_width == 0 || *image_export_height == 0 {
                image_export_width.set(viewport_export_width);
                image_export_height.set(viewport_export_height);
                image_export_aspect_ratio
                    .set(viewport_export_width as f64 / viewport_export_height.max(1) as f64);
            } else if *image_export_aspect_ratio <= 0.0 {
                image_export_aspect_ratio
                    .set(*image_export_width as f64 / (*image_export_height).max(1) as f64);
            }
            image_export_error.set(None);
            image_export_notice.set(None);
            image_export_crop_drag.set(None);
            image_export_open.set(true);
        })
    };

    let on_close_image_export = {
        let image_export_open = image_export_open.clone();
        let image_export_crop_drag = image_export_crop_drag.clone();
        Callback::from(move |_| {
            image_export_crop_drag.set(None);
            image_export_open.set(false);
        })
    };

    let on_image_export_dialog_click = Callback::from(|event: web_sys::MouseEvent| {
        event.stop_propagation();
    });

    let on_image_width_input = {
        let width = image_export_width.clone();
        let height = image_export_height.clone();
        let lock_aspect = image_export_lock_aspect.clone();
        let aspect_ratio = image_export_aspect_ratio.clone();
        Callback::from(move |event: web_sys::InputEvent| {
            let Some(input) = event.target_dyn_into::<HtmlInputElement>() else {
                return;
            };
            let Ok(parsed) = input.value().trim().parse::<i64>() else {
                return;
            };
            if !(IMAGE_EXPORT_MIN_DIMENSION as i64..=IMAGE_EXPORT_MAX_DIMENSION as i64)
                .contains(&parsed)
            {
                return;
            }
            let next_width = parsed as u32;
            if *lock_aspect {
                let ratio = if *aspect_ratio > 0.0 {
                    *aspect_ratio
                } else {
                    viewport_export_width as f64 / viewport_export_height.max(1) as f64
                };
                let next_height = (next_width as f64 / ratio).round() as i64;
                height.set(clamp_image_dimension(next_height));
            }
            width.set(next_width);
        })
    };

    let on_image_width_change = {
        let width = image_export_width.clone();
        let height = image_export_height.clone();
        let lock_aspect = image_export_lock_aspect.clone();
        let aspect_ratio = image_export_aspect_ratio.clone();
        Callback::from(move |event: Event| {
            let Some(input) = event.target_dyn_into::<HtmlInputElement>() else {
                return;
            };
            let parsed = input.value().trim().parse::<i64>().unwrap_or(*width as i64);
            let next_width = clamp_image_dimension(parsed);
            if *lock_aspect {
                let ratio = if *aspect_ratio > 0.0 {
                    *aspect_ratio
                } else {
                    viewport_export_width as f64 / viewport_export_height.max(1) as f64
                };
                let next_height = (next_width as f64 / ratio).round() as i64;
                height.set(clamp_image_dimension(next_height));
            }
            width.set(next_width);
            input.set_value(&next_width.to_string());
        })
    };

    let on_image_height_input = {
        let width = image_export_width.clone();
        let height = image_export_height.clone();
        let lock_aspect = image_export_lock_aspect.clone();
        let aspect_ratio = image_export_aspect_ratio.clone();
        Callback::from(move |event: web_sys::InputEvent| {
            let Some(input) = event.target_dyn_into::<HtmlInputElement>() else {
                return;
            };
            let Ok(parsed) = input.value().trim().parse::<i64>() else {
                return;
            };
            if !(IMAGE_EXPORT_MIN_DIMENSION as i64..=IMAGE_EXPORT_MAX_DIMENSION as i64)
                .contains(&parsed)
            {
                return;
            }
            let next_height = parsed as u32;
            if *lock_aspect {
                let ratio = if *aspect_ratio > 0.0 {
                    *aspect_ratio
                } else {
                    viewport_export_width as f64 / viewport_export_height.max(1) as f64
                };
                let next_width = (next_height as f64 * ratio).round() as i64;
                width.set(clamp_image_dimension(next_width));
            }
            height.set(next_height);
        })
    };

    let on_image_height_change = {
        let width = image_export_width.clone();
        let height = image_export_height.clone();
        let lock_aspect = image_export_lock_aspect.clone();
        let aspect_ratio = image_export_aspect_ratio.clone();
        Callback::from(move |event: Event| {
            let Some(input) = event.target_dyn_into::<HtmlInputElement>() else {
                return;
            };
            let parsed = input
                .value()
                .trim()
                .parse::<i64>()
                .unwrap_or(*height as i64);
            let next_height = clamp_image_dimension(parsed);
            if *lock_aspect {
                let ratio = if *aspect_ratio > 0.0 {
                    *aspect_ratio
                } else {
                    viewport_export_width as f64 / viewport_export_height.max(1) as f64
                };
                let next_width = (next_height as f64 * ratio).round() as i64;
                width.set(clamp_image_dimension(next_width));
            }
            height.set(next_height);
            input.set_value(&next_height.to_string());
        })
    };

    let on_image_aspect_change = {
        let width = image_export_width.clone();
        let height = image_export_height.clone();
        let aspect_ratio = image_export_aspect_ratio.clone();
        let lock_aspect = image_export_lock_aspect.clone();
        Callback::from(move |event: Event| {
            let Some(input) = event.target_dyn_into::<HtmlInputElement>() else {
                return;
            };
            if input.checked() {
                aspect_ratio.set((*width).max(1) as f64 / (*height).max(1) as f64);
            }
            lock_aspect.set(input.checked());
        })
    };

    let on_image_preset_change = {
        let width = image_export_width.clone();
        let height = image_export_height.clone();
        let aspect_ratio = image_export_aspect_ratio.clone();
        Callback::from(move |event: Event| {
            let Some(select) = event.target_dyn_into::<HtmlSelectElement>() else {
                return;
            };
            let dimensions = match select.value().as_str() {
                "canvas" => Some((viewport_export_width, viewport_export_height)),
                "hd" => Some((1280, 720)),
                "fhd" => Some((1920, 1080)),
                "qhd" => Some((2560, 1440)),
                "uhd" => Some((3840, 2160)),
                _ => None,
            };
            if let Some((next_width, next_height)) = dimensions {
                let next_width = clamp_image_dimension(next_width as i64);
                let next_height = clamp_image_dimension(next_height as i64);
                width.set(next_width);
                height.set(next_height);
                aspect_ratio.set(next_width as f64 / next_height.max(1) as f64);
            }
        })
    };

    let on_image_format_change = {
        let format = image_export_format.clone();
        Callback::from(move |event: Event| {
            let Some(select) = event.target_dyn_into::<HtmlSelectElement>() else {
                return;
            };
            if let Some(next_format) = ImageExportFormat::from_key(&select.value()) {
                format.set(next_format);
            }
        })
    };

    let on_image_quality_input = {
        let quality = image_export_quality.clone();
        Callback::from(move |event: web_sys::InputEvent| {
            let Some(input) = event.target_dyn_into::<HtmlInputElement>() else {
                return;
            };
            if let Ok(value) = input.value().parse::<u32>() {
                quality.set(value.clamp(1, 100));
            }
        })
    };

    let on_image_grid_change = {
        let image_export_grid = image_export_grid.clone();
        Callback::from(move |event: Event| {
            let Some(input) = event.target_dyn_into::<HtmlInputElement>() else {
                return;
            };
            image_export_grid.set(input.checked());
        })
    };

    let on_reset_image_crop = {
        let image_export_crop = image_export_crop.clone();
        let image_export_crop_drag = image_export_crop_drag.clone();
        Callback::from(move |_| {
            image_export_crop_drag.set(None);
            image_export_crop.set(ExportCrop::full());
        })
    };

    let on_image_crop_pointer_down = {
        let image_export_layer_ref = image_export_layer_ref.clone();
        let image_export_crop = image_export_crop.clone();
        let image_export_crop_drag = image_export_crop_drag.clone();
        Callback::from(move |event: web_sys::PointerEvent| {
            if event.button() != 0 {
                return;
            }
            let Some(target) = event
                .target()
                .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
            else {
                return;
            };
            let Some(handle) = target
                .get_attribute("data-crop-handle")
                .and_then(|key| CropHandle::from_key(&key))
            else {
                return;
            };
            let Some(layer) = image_export_layer_ref.cast::<web_sys::HtmlElement>() else {
                return;
            };
            let rect = layer.get_bounding_client_rect();
            if rect.width() <= 0.0 || rect.height() <= 0.0 {
                return;
            }
            event.prevent_default();
            event.stop_propagation();
            let _ = layer.set_pointer_capture(event.pointer_id());
            image_export_crop_drag.set(Some(CropDragState {
                handle,
                start_client_x: event.client_x() as f64,
                start_client_y: event.client_y() as f64,
                layer_width: rect.width(),
                layer_height: rect.height(),
                start_crop: *image_export_crop,
            }));
        })
    };

    let on_image_crop_pointer_move = {
        let image_export_crop = image_export_crop.clone();
        let image_export_crop_drag = image_export_crop_drag.clone();
        Callback::from(move |event: web_sys::PointerEvent| {
            let Some(drag) = *image_export_crop_drag else {
                return;
            };
            event.prevent_default();
            let dx = (event.client_x() as f64 - drag.start_client_x) / drag.layer_width;
            let dy = (event.client_y() as f64 - drag.start_client_y) / drag.layer_height;
            let next_crop = drag.start_crop.apply_drag(drag.handle, dx, dy);
            if next_crop != *image_export_crop {
                image_export_crop.set(next_crop);
            }
        })
    };

    let on_image_crop_pointer_up = {
        let image_export_layer_ref = image_export_layer_ref.clone();
        let image_export_crop_drag = image_export_crop_drag.clone();
        Callback::from(move |event: web_sys::PointerEvent| {
            if image_export_crop_drag.is_none() {
                return;
            }
            if let Some(layer) = image_export_layer_ref.cast::<web_sys::HtmlElement>() {
                let _ = layer.release_pointer_capture(event.pointer_id());
            }
            image_export_crop_drag.set(None);
        })
    };

    let on_copy_image = {
        let points = points.clone();
        let shapes = shapes.clone();
        let width = image_export_width.clone();
        let height = image_export_height.clone();
        let image_export_grid = image_export_grid.clone();
        let image_export_crop = image_export_crop.clone();
        let image_export_error = image_export_error.clone();
        let image_export_notice = image_export_notice.clone();
        Callback::from(move |_| {
            let output_width = clamp_image_dimension(*width as i64);
            let output_height = clamp_image_dimension(*height as i64);
            let region = image_export_crop.to_source_region(viewport_width, viewport_height);
            let Some(data_url) = render_image_data_url(
                &points,
                &shapes,
                viewport_width,
                viewport_height,
                region,
                output_width,
                output_height,
                "png",
                1.0,
                *image_export_grid,
            ) else {
                image_export_notice.set(None);
                image_export_error.set(Some(
                    "Could not generate the image. Try a smaller output size.".to_string(),
                ));
                return;
            };
            let Some(window) = web_sys::window() else {
                image_export_notice.set(None);
                image_export_error.set(Some("Could not access the clipboard.".to_string()));
                return;
            };
            let desktop_handled =
                js_sys::Reflect::get(&window, &JsValue::from_str("__cetzDesktopCopyImage"))
                    .ok()
                    .and_then(|bridge| bridge.dyn_into::<js_sys::Function>().ok())
                    .and_then(|function| {
                        function
                            .call1(&JsValue::UNDEFINED, &JsValue::from_str(&data_url))
                            .ok()
                    })
                    .and_then(|result| result.as_bool())
                    .unwrap_or(false);
            image_export_error.set(None);
            image_export_notice.set(Some("Copying image to clipboard…".to_string()));
            if desktop_handled {
                return;
            }
            let copied =
                js_sys::Reflect::get(&window, &JsValue::from_str("__cetzCopyImageToClipboard"))
                    .ok()
                    .and_then(|helper| helper.dyn_into::<js_sys::Function>().ok())
                    .is_some_and(|function| {
                        function
                            .call1(&JsValue::UNDEFINED, &JsValue::from_str(&data_url))
                            .is_ok()
                    });
            if !copied {
                image_export_notice.set(None);
                image_export_error.set(Some(
                    "Image clipboard copy is not available in this environment.".to_string(),
                ));
            }
        })
    };

    let on_save_image = {
        let points = points.clone();
        let shapes = shapes.clone();
        let width = image_export_width.clone();
        let height = image_export_height.clone();
        let format = image_export_format.clone();
        let quality = image_export_quality.clone();
        let image_export_grid = image_export_grid.clone();
        let image_export_crop = image_export_crop.clone();
        let image_export_error = image_export_error.clone();
        let image_export_notice = image_export_notice.clone();
        Callback::from(move |_| {
            let output_width = clamp_image_dimension(*width as i64);
            let output_height = clamp_image_dimension(*height as i64);
            let output_format = *format;
            let region = image_export_crop.to_source_region(viewport_width, viewport_height);
            let Some(data_url) = render_image_data_url(
                &points,
                &shapes,
                viewport_width,
                viewport_height,
                region,
                output_width,
                output_height,
                output_format.key(),
                *quality as f64 / 100.0,
                *image_export_grid,
            ) else {
                image_export_notice.set(None);
                image_export_error.set(Some(
                    "Could not generate the image. Try a smaller output size.".to_string(),
                ));
                return;
            };
            let filename = format!("cetz-drawing.{}", output_format.key());
            let Some(window) = web_sys::window() else {
                image_export_notice.set(None);
                image_export_error.set(Some("Could not open the save dialog.".to_string()));
                return;
            };
            let saved_by_desktop =
                js_sys::Reflect::get(&window, &JsValue::from_str("__cetzDesktopSaveImageFile"))
                    .ok()
                    .and_then(|bridge| bridge.dyn_into::<js_sys::Function>().ok())
                    .and_then(|function| {
                        function
                            .call2(
                                &JsValue::UNDEFINED,
                                &JsValue::from_str(&filename),
                                &JsValue::from_str(&data_url),
                            )
                            .ok()
                    })
                    .and_then(|result| result.as_bool())
                    .unwrap_or(false);
            if saved_by_desktop {
                image_export_error.set(None);
                image_export_notice.set(Some(
                    "Choose a destination folder for the image…".to_string(),
                ));
                return;
            }
            image_export_error.set(None);
            image_export_notice.set(Some("Preparing image save…".to_string()));
            let browser_handled =
                js_sys::Reflect::get(&window, &JsValue::from_str("__cetzSaveImageToFile"))
                    .ok()
                    .and_then(|helper| helper.dyn_into::<js_sys::Function>().ok())
                    .is_some_and(|function| {
                        function
                            .call2(
                                &JsValue::UNDEFINED,
                                &JsValue::from_str(&data_url),
                                &JsValue::from_str(&filename),
                            )
                            .is_ok()
                    });
            if browser_handled {
                return;
            }
            if let Some(document) = window.document() {
                if let Ok(element) = document.create_element("a") {
                    if let Ok(anchor) = element.dyn_into::<web_sys::HtmlAnchorElement>() {
                        anchor.set_href(&data_url);
                        anchor.set_download(&filename);
                        anchor.click();
                    }
                }
            }
            image_export_notice.set(Some("Image download started.".to_string()));
        })
    };

    let on_copy_export = {
        let export_code = export_code.clone();
        let copy_feedback = copy_feedback.clone();
        Callback::from(move |_| {
            if let Some(window) = web_sys::window() {
                let copied_by_desktop =
                    js_sys::Reflect::get(&window, &JsValue::from_str("__cetzDesktopCopyText"))
                        .ok()
                        .and_then(|bridge| bridge.dyn_into::<js_sys::Function>().ok())
                        .and_then(|function| {
                            function
                                .call1(&JsValue::UNDEFINED, &JsValue::from_str(&export_code))
                                .ok()
                        })
                        .and_then(|result| result.as_bool())
                        .unwrap_or(false);
                if !copied_by_desktop {
                    let _ = window.navigator().clipboard().write_text(&export_code);
                }
                copy_feedback.set(true);
            }
        })
    };

    let on_download_export = {
        let export_code = export_code.clone();
        Callback::from(move |_| {
            if let Some(window) = web_sys::window() {
                let saved_by_desktop =
                    js_sys::Reflect::get(&window, &JsValue::from_str("__cetzDesktopSaveFile"))
                        .ok()
                        .and_then(|bridge| bridge.dyn_into::<js_sys::Function>().ok())
                        .and_then(|function| {
                            function
                                .call2(
                                    &JsValue::UNDEFINED,
                                    &JsValue::from_str("cetz-drawing.typ"),
                                    &JsValue::from_str(&export_code),
                                )
                                .ok()
                        })
                        .and_then(|result| result.as_bool())
                        .unwrap_or(false);
                if saved_by_desktop {
                    return;
                }
                if let Some(document) = window.document() {
                    if let Ok(element) = document.create_element("a") {
                        if let Ok(anchor) = element.dyn_into::<web_sys::HtmlAnchorElement>() {
                            let encoded = js_sys::encode_uri_component(&export_code);
                            let href = format!(
                                "data:text/plain;charset=utf-8,{}",
                                encoded.as_string().unwrap_or_default()
                            );
                            anchor.set_href(&href);
                            anchor.set_download("cetz-drawing.typ");
                            anchor.click();
                        }
                    }
                }
            }
        })
    };

    let on_export_grid_change = {
        let export_grid = export_grid.clone();
        Callback::from(move |event: Event| {
            let Some(input) = event.target_dyn_into::<HtmlInputElement>() else {
                return;
            };
            export_grid.set(input.checked());
        })
    };

    let on_import_code_input = {
        let import_code = import_code.clone();
        let import_status = import_status.clone();
        Callback::from(move |event: web_sys::InputEvent| {
            let Some(input) = event.target_dyn_into::<web_sys::HtmlTextAreaElement>() else {
                return;
            };
            import_code.set(input.value());
            import_status.set(None);
        })
    };

    let on_import_code = {
        let points = points.clone();
        let shapes = shapes.clone();
        let pending = pending.clone();
        let selection = selection.clone();
        let selection_drag_last = selection_drag_last.clone();
        let scale_drag = scale_drag.clone();
        let sweep = sweep.clone();
        let drag_undo_recorded = drag_undo_recorded.clone();
        let cursor = cursor.clone();
        let undo_stack = undo_stack.clone();
        let import_code = import_code.clone();
        let import_status = import_status.clone();
        Callback::from(move |_| match import_cetz(&import_code) {
            Ok(mut drawing) => {
                drawing.ensure_visible(viewport_width, viewport_height);
                let imported_points = drawing.points.iter().filter(|slot| slot.is_some()).count();
                let imported_shapes = drawing.shapes.iter().filter(|slot| slot.is_some()).count();
                push_undo_snapshot(&undo_stack, &points, &shapes);
                points.set(drawing.points);
                shapes.set(drawing.shapes);
                pending.set(Pending::default());
                selection.set(Selection::default());
                selection_drag_last.set(None);
                scale_drag.set(None);
                sweep.set(None);
                drag_undo_recorded.set(false);
                cursor.set(None);
                import_status.set(Some((
                    true,
                    format!(
                        "Imported {} point{} and {} shape{}.",
                        imported_points,
                        if imported_points == 1 { "" } else { "s" },
                        imported_shapes,
                        if imported_shapes == 1 { "" } else { "s" }
                    ),
                )));
            }
            Err(message) => {
                import_status.set(Some((false, message)));
            }
        })
    };

    let first_point = selection
        .points
        .iter()
        .find_map(|&index| points.get(index).and_then(|point| point.as_ref()));
    let first_shape = selection
        .shapes
        .iter()
        .find_map(|&index| shapes.get(index).and_then(|shape| shape.as_ref()));

    let point_section = if let Some(point) = first_point {
        let name_field = if selection.points.len() == 1 {
            let on_style_change = on_style_change.clone();
            let name = point.name.clone();
            html! {
                <label class="field">
                    <span class="field-label">{"Name"}</span>
                    <input
                        class="field-input"
                        type="text"
                        data-field="point.name"
                        value={name}
                        onchange={on_style_change}
                    />
                </label>
            }
        } else {
            html! {}
        };
        let on_color = on_style_change.clone();
        let on_radius = on_style_change.clone();
        let on_label_position = on_style_change.clone();
        let on_show_point = on_style_change.clone();
        let on_show_label = on_style_change.clone();
        let color = normalize_hex_color(&point.style.color);
        let radius = format_number(point.style.radius);
        let radius_display = format!("{:.1} px", point.style.radius);
        let label_position = point.style.label_position;
        let label_key = label_position.key();
        let show_point = point.style.show_point;
        let show_label = point.style.show_label;
        html! {
            <div class="panel-group">
                <div class="panel-group-title">
                    {format!("Point ({})", selection.points.len())}
                </div>
                {name_field}
                <label class="field">
                    <span class="field-label">{"Name position"}</span>
                    <select class="field-select" key={format!("point-label-position-{}", label_key)} data-field="point.label_position" onchange={on_label_position}>
                        <option value="north" selected={label_key == "north"}>{"Above (N)"}</option>
                        <option value="north-east" selected={label_key == "north-east"}>{"Upper right (NE)"}</option>
                        <option value="east" selected={label_key == "east"}>{"Right (E)"}</option>
                        <option value="south-east" selected={label_key == "south-east"}>{"Lower right (SE)"}</option>
                        <option value="south" selected={label_key == "south"}>{"Below (S)"}</option>
                        <option value="south-west" selected={label_key == "south-west"}>{"Lower left (SW)"}</option>
                        <option value="west" selected={label_key == "west"}>{"Left (W)"}</option>
                        <option value="north-west" selected={label_key == "north-west"}>{"Upper left (NW)"}</option>
                    </select>
                </label>
                <label class="field field-checkbox">
                    <input type="checkbox" data-field="point.show_point" checked={show_point} onchange={on_show_point} />
                    <span class="field-label">{"Show point"}</span>
                </label>
                <label class="field field-checkbox">
                    <input type="checkbox" data-field="point.show_label" checked={show_label} onchange={on_show_label} />
                    <span class="field-label">{"Show name"}</span>
                </label>
                <label class="field">
                    <span class="field-label">{"Color"}</span>
                    <input class="field-color" type="color" data-field="point.color" value={color} onchange={on_color} />
                </label>
                <label class="field">
                    <span class="field-label">{"Radius"}</span>
                    <input class="field-range" type="range" min="2" max="16" step="0.5" data-field="point.radius" value={radius} onchange={on_radius} />
                    <span class="field-value">{radius_display}</span>
                </label>
            </div>
        }
    } else {
        html! {}
    };

    let shape_section = if let Some(shape_obj) = first_shape {
        let style = &shape_obj.style;
        let dash_key = style.dash.key();
        let style_count = selection.shapes.len();
        let stroke = normalize_hex_color(&style.stroke);
        let thickness = format_number(style.thickness);
        let thickness_display = format!("{:.1} px", style.thickness);
        let opacity = format_number(style.opacity * 100.0);
        let opacity_display = format!("{:.0}%", style.opacity * 100.0);
        let cap = style.cap.as_str();
        let join = style.join.as_str();
        let show_shape = style.show_shape;
        let has_fill = style.fill.is_some();
        let fill_color = style
            .fill
            .as_deref()
            .map(normalize_hex_color)
            .unwrap_or_else(|| "#3b82f6".to_string());
        let fill_opacity = format_number(style.fill_opacity * 100.0);
        let fill_opacity_display = format!("{:.0}%", style.fill_opacity * 100.0);

        let name_field = if selection.shapes.len() == 1 {
            let on_name = on_style_change.clone();
            let name = shape_obj.name.clone();
            html! {
                <label class="field">
                    <span class="field-label">{"Name"}</span>
                    <input
                        class="field-input"
                        type="text"
                        data-field="shape.name"
                        value={name}
                        placeholder="Optional"
                        onchange={on_name}
                    />
                </label>
            }
        } else {
            html! {}
        };

        let custom_dash_field = if let DashStyle::Custom(values) = &style.dash {
            let text = values
                .iter()
                .map(|value| format_number(*value))
                .collect::<Vec<_>>()
                .join(", ");
            let on_custom_dash = on_style_change.clone();
            html! {
                <label class="field">
                    <span class="field-label">{"Custom dash"}</span>
                    <input
                        class="field-input"
                        type="text"
                        data-field="shape.dash_custom"
                        value={text}
                        placeholder="8, 4"
                        onchange={on_custom_dash}
                    />
                </label>
            }
        } else {
            html! {}
        };

        let on_stroke = on_style_change.clone();
        let on_thickness = on_style_change.clone();
        let on_dash = on_style_change.clone();
        let on_opacity = on_style_change.clone();
        let on_cap = on_style_change.clone();
        let on_join = on_style_change.clone();
        let on_fill_enabled = on_style_change.clone();
        let on_fill_color = on_style_change.clone();
        let on_fill_opacity = on_style_change.clone();
        let on_show_shape = on_style_change.clone();

        html! {
            <div class="panel-group">
                <div class="panel-group-title">
                    {format!("Shape ({})", style_count)}
                </div>
                {name_field}
                <label class="field field-checkbox">
                    <input type="checkbox" data-field="shape.show_shape" checked={show_shape} onchange={on_show_shape} />
                    <span class="field-label">{"Show shape"}</span>
                </label>
                <label class="field">
                    <span class="field-label">{"Stroke"}</span>
                    <input class="field-color" type="color" data-field="shape.stroke" value={stroke} onchange={on_stroke} />
                </label>
                <label class="field">
                    <span class="field-label">{"Thickness"}</span>
                    <input class="field-range" type="range" min="0.5" max="16" step="0.5" data-field="shape.thickness" value={thickness} onchange={on_thickness} />
                    <span class="field-value">{thickness_display}</span>
                </label>
                <label class="field">
                    <span class="field-label">{"Dash"}</span>
                    <select class="field-select" key={format!("shape-dash-{}", dash_key)} data-field="shape.dash" onchange={on_dash}>
                        <option value="solid" selected={dash_key == "solid"}>{"Solid"}</option>
                        <option value="dashed" selected={dash_key == "dashed"}>{"Dashed"}</option>
                        <option value="dotted" selected={dash_key == "dotted"}>{"Dotted"}</option>
                        <option value="dash-dotted" selected={dash_key == "dash-dotted"}>{"Dash-dotted"}</option>
                        <option value="custom" selected={dash_key == "custom"}>{"Custom"}</option>
                    </select>
                </label>
                {custom_dash_field}
                <label class="field">
                    <span class="field-label">{"Opacity"}</span>
                    <input class="field-range" type="range" min="0" max="100" step="1" data-field="shape.opacity" value={opacity} onchange={on_opacity} />
                    <span class="field-value">{opacity_display}</span>
                </label>
                <label class="field">
                    <span class="field-label">{"Cap"}</span>
                    <select class="field-select" key={format!("shape-cap-{}", cap)} data-field="shape.cap" onchange={on_cap}>
                        <option value="butt" selected={cap == "butt"}>{"Butt"}</option>
                        <option value="round" selected={cap == "round"}>{"Round"}</option>
                        <option value="square" selected={cap == "square"}>{"Square"}</option>
                    </select>
                </label>
                <label class="field">
                    <span class="field-label">{"Join"}</span>
                    <select class="field-select" key={format!("shape-join-{}", join)} data-field="shape.join" onchange={on_join}>
                        <option value="miter" selected={join == "miter"}>{"Miter"}</option>
                        <option value="round" selected={join == "round"}>{"Round"}</option>
                        <option value="bevel" selected={join == "bevel"}>{"Bevel"}</option>
                    </select>
                </label>
                <label class="field field-checkbox">
                    <input type="checkbox" data-field="shape.fill_enabled" checked={has_fill} onchange={on_fill_enabled} />
                    <span class="field-label">{"Fill"}</span>
                </label>
                <label class="field">
                    <span class="field-label">{"Fill color"}</span>
                    <input class="field-color" type="color" data-field="shape.fill" value={fill_color} disabled={!has_fill} onchange={on_fill_color} />
                </label>
                <label class="field">
                    <span class="field-label">{"Fill opacity"}</span>
                    <input class="field-range" type="range" min="0" max="100" step="1" data-field="shape.fill_opacity" value={fill_opacity} disabled={!has_fill} onchange={on_fill_opacity} />
                    <span class="field-value">{fill_opacity_display}</span>
                </label>
            </div>
        }
    } else {
        html! {}
    };

    let selection_section = if selection.is_empty() {
        html! {
            <p class="panel-note">
                {"Select points or shapes in Select mode to edit their style."}
            </p>
        }
    } else {
        html! {
            <>
                {point_section}
                {shape_section}
            </>
        }
    };

    let copy_label = if *copy_feedback {
        "Copied!"
    } else {
        "Copy Code"
    };
    let import_status_section = match &*import_status {
        Some((true, message)) => html! {
            <p class="import-status">{message.clone()}</p>
        },
        Some((false, message)) => html! {
            <p class="import-status error">{message.clone()}</p>
        },
        None => html! {},
    };
    let can_import = !import_code.trim().is_empty();
    let current_selection = (*selection).clone();
    let can_make_convex_polygon =
        convex_hull_indices(&points, &current_selection.points).len() >= 3;

    let image_export_display_width = if *image_export_width == 0 {
        viewport_export_width
    } else {
        (*image_export_width).clamp(IMAGE_EXPORT_MIN_DIMENSION, IMAGE_EXPORT_MAX_DIMENSION)
    };
    let image_export_display_height = if *image_export_height == 0 {
        viewport_export_height
    } else {
        (*image_export_height).clamp(IMAGE_EXPORT_MIN_DIMENSION, IMAGE_EXPORT_MAX_DIMENSION)
    };
    let image_export_preset = if (image_export_display_width, image_export_display_height)
        == (viewport_export_width, viewport_export_height)
    {
        "canvas"
    } else {
        match (image_export_display_width, image_export_display_height) {
            (1280, 720) => "hd",
            (1920, 1080) => "fhd",
            (2560, 1440) => "qhd",
            (3840, 2160) => "uhd",
            _ => "custom",
        }
    };
    let image_export_format_key = (*image_export_format).key();
    let image_export_is_jpg = *image_export_format == ImageExportFormat::Jpg;
    let image_export_crop_value = *image_export_crop;
    let crop_px_x = image_export_crop_value.x * viewport_width;
    let crop_px_y = image_export_crop_value.y * viewport_height;
    let crop_px_width = image_export_crop_value.width * viewport_width;
    let crop_px_height = image_export_crop_value.height * viewport_height;
    let crop_box_style = format!(
        "left: {:.4}%; top: {:.4}%; width: {:.4}%; height: {:.4}%;",
        image_export_crop_value.x * 100.0,
        image_export_crop_value.y * 100.0,
        image_export_crop_value.width * 100.0,
        image_export_crop_value.height * 100.0,
    );
    let image_export_crop_is_full = image_export_crop_value.is_full();
    let crop_aspect = crop_px_width / crop_px_height.max(1e-6);
    let output_aspect =
        image_export_display_width as f64 / image_export_display_height.max(1) as f64;
    let image_export_aspect_mismatch =
        (crop_aspect - output_aspect).abs() / crop_aspect.max(1e-6) > 0.01;
    let image_export_preview = use_memo(
        (
            *image_export_open,
            (*points).clone(),
            (*shapes).clone(),
            viewport_width,
            viewport_height,
            image_export_format_key,
            *image_export_quality,
            *image_export_grid,
        ),
        |deps| {
            if !deps.0 {
                return None;
            }
            let source_width = deps.3;
            let source_height = deps.4;
            let (preview_width, preview_height) = fit_image_preview(
                source_width.round().max(1.0) as u32,
                source_height.round().max(1.0) as u32,
                IMAGE_EXPORT_PREVIEW_MAX_EDGE,
            );
            render_image_data_url(
                &deps.1,
                &deps.2,
                source_width,
                source_height,
                SourceRegion {
                    x: 0.0,
                    y: 0.0,
                    width: source_width,
                    height: source_height,
                },
                preview_width,
                preview_height,
                deps.5,
                deps.6 as f64 / 100.0,
                deps.7,
            )
        },
    );
    let image_export_modal = if *image_export_open {
        let preview = if let Some(url) = image_export_preview.as_ref() {
            html! {
                <div class="image-export-crop-stage">
                    <img class="image-export-preview" src={url.clone()} alt="Canvas preview" />
                    <div
                        ref={image_export_layer_ref.clone()}
                        class="image-export-crop-layer"
                        onpointerdown={on_image_crop_pointer_down}
                        onpointermove={on_image_crop_pointer_move}
                        onpointerup={on_image_crop_pointer_up.clone()}
                        onpointercancel={on_image_crop_pointer_up}
                    >
                        <div
                            class="image-export-crop-box"
                            style={crop_box_style.clone()}
                            data-crop-handle="move"
                        >
                            <div class="image-export-crop-handle handle-nw" data-crop-handle="nw"></div>
                            <div class="image-export-crop-handle handle-n" data-crop-handle="n"></div>
                            <div class="image-export-crop-handle handle-ne" data-crop-handle="ne"></div>
                            <div class="image-export-crop-handle handle-e" data-crop-handle="e"></div>
                            <div class="image-export-crop-handle handle-se" data-crop-handle="se"></div>
                            <div class="image-export-crop-handle handle-s" data-crop-handle="s"></div>
                            <div class="image-export-crop-handle handle-sw" data-crop-handle="sw"></div>
                            <div class="image-export-crop-handle handle-w" data-crop-handle="w"></div>
                        </div>
                    </div>
                </div>
            }
        } else {
            html! {
                <div class="image-export-preview-empty">
                    {"Preview unavailable for these settings."}
                </div>
            }
        };
        let format_label = if image_export_is_jpg { "JPG" } else { "PNG" };
        let quality_display = format!("{}%", *image_export_quality);
        let error_section = match &*image_export_error {
            Some(message) => html! {
                <p class="image-export-error">{message.clone()}</p>
            },
            None => html! {},
        };
        let notice_section = match &*image_export_notice {
            Some(message) => html! {
                <p class="image-export-notice">{message.clone()}</p>
            },
            None => html! {},
        };
        let aspect_warning = if image_export_aspect_mismatch {
            html! {
                <p class="image-export-warning">
                    {"Crop and output aspect ratios differ; the cropped region will be stretched to the output size."}
                </p>
            }
        } else {
            html! {}
        };
        let preview_note =
            "Drag the box to move the export region, or drag its handles to resize it.";
        html! {
            <div class="modal-backdrop" onclick={on_close_image_export.clone()}>
                <div
                    class="image-export-modal"
                    role="dialog"
                    aria-modal="true"
                    aria-labelledby="image-export-title"
                    onclick={on_image_export_dialog_click}
                >
                    <div class="image-export-header">
                        <div>
                            <h2 id="image-export-title" class="image-export-title">
                                {"Export Image"}
                            </h2>
                            <p class="panel-note">
                                {"Choose the canvas region, then copy the image to the clipboard or save it to a folder."}
                            </p>
                        </div>
                        <button
                            type="button"
                            class="image-export-close"
                            aria-label="Close image export"
                            onclick={on_close_image_export.clone()}
                        >
                            {"×"}
                        </button>
                    </div>
                    <div class="image-export-body">
                        <div class="image-export-preview-pane">
                            <div class="image-export-preview-frame">
                                {preview}
                            </div>
                            <div class="image-export-summary">
                                {format!(
                                    "Crop region: {:.0}, {:.0} · {:.0} × {:.0} px",
                                    crop_px_x,
                                    crop_px_y,
                                    crop_px_width,
                                    crop_px_height
                                )}
                            </div>
                            <div class="image-export-summary secondary">
                                {format!(
                                    "Output: {} × {} px · {} · cetz-drawing.{}",
                                    image_export_display_width,
                                    image_export_display_height,
                                    format_label,
                                    image_export_format_key
                                )}
                            </div>
                            {aspect_warning}
                            <p class="image-export-preview-note">{preview_note}</p>
                        </div>
                        <div class="image-export-controls">
                            <div class="image-export-control-group">
                                <div class="panel-group-title">{"Size & Resolution"}</div>
                                <label class="field">
                                    <span class="field-label">{"Preset"}</span>
                                    <select
                                        class="field-select"
                                        key={format!("image-export-preset-{}", image_export_preset)}
                                        onchange={on_image_preset_change}
                                    >
                                        <option value="canvas" selected={image_export_preset == "canvas"}>
                                            {format!(
                                                "Canvas ({}×{})",
                                                viewport_export_width, viewport_export_height
                                            )}
                                        </option>
                                        <option value="hd" selected={image_export_preset == "hd"}>
                                            {"HD (1280×720)"}
                                        </option>
                                        <option value="fhd" selected={image_export_preset == "fhd"}>
                                            {"Full HD (1920×1080)"}
                                        </option>
                                        <option value="qhd" selected={image_export_preset == "qhd"}>
                                            {"QHD (2560×1440)"}
                                        </option>
                                        <option value="uhd" selected={image_export_preset == "uhd"}>
                                            {"4K UHD (3840×2160)"}
                                        </option>
                                        <option value="custom" selected={image_export_preset == "custom"}>
                                            {"Custom"}
                                        </option>
                                    </select>
                                </label>
                                <label class="field">
                                    <span class="field-label">{"Width (px)"}</span>
                                    <input
                                        class="field-input"
                                        type="number"
                                        min={IMAGE_EXPORT_MIN_DIMENSION.to_string()}
                                        max={IMAGE_EXPORT_MAX_DIMENSION.to_string()}
                                        step="1"
                                        value={image_export_display_width.to_string()}
                                        oninput={on_image_width_input}
                                        onchange={on_image_width_change}
                                    />
                                </label>
                                <label class="field">
                                    <span class="field-label">{"Height (px)"}</span>
                                    <input
                                        class="field-input"
                                        type="number"
                                        min={IMAGE_EXPORT_MIN_DIMENSION.to_string()}
                                        max={IMAGE_EXPORT_MAX_DIMENSION.to_string()}
                                        step="1"
                                        value={image_export_display_height.to_string()}
                                        oninput={on_image_height_input}
                                        onchange={on_image_height_change}
                                    />
                                </label>
                                <label class="field field-checkbox">
                                    <input
                                        type="checkbox"
                                        checked={*image_export_lock_aspect}
                                        onchange={on_image_aspect_change}
                                    />
                                    <span class="field-label">{"Lock aspect ratio"}</span>
                                </label>
                            </div>
                            <div class="image-export-control-group">
                                <div class="panel-group-title">{"File Type"}</div>
                                <label class="field">
                                    <span class="field-label">{"Format"}</span>
                                    <select
                                        class="field-select"
                                        key={format!(
                                            "image-export-format-{}",
                                            image_export_format_key
                                        )}
                                        onchange={on_image_format_change}
                                    >
                                        <option value="png" selected={!image_export_is_jpg}>
                                            {"PNG (lossless)"}
                                        </option>
                                        <option value="jpg" selected={image_export_is_jpg}>
                                            {"JPG (smaller)"}
                                        </option>
                                    </select>
                                </label>
                                <label class="field">
                                    <span class="field-label">{"Quality"}</span>
                                    <input
                                        class="field-range"
                                        type="range"
                                        min="1"
                                        max="100"
                                        step="1"
                                        value={(*image_export_quality).to_string()}
                                        disabled={!image_export_is_jpg}
                                        oninput={on_image_quality_input}
                                    />
                                    <span class="field-value">{quality_display}</span>
                                </label>
                                <p class="panel-note">
                                    {"JPG uses the quality setting above; PNG is lossless."}
                                </p>
                            </div>
                            <div class="image-export-control-group">
                                <div class="panel-group-title">{"Options"}</div>
                                <label class="field field-checkbox">
                                    <input
                                        type="checkbox"
                                        checked={*image_export_grid}
                                        onchange={on_image_grid_change}
                                    />
                                    <span class="field-label">{"Include dashed grid"}</span>
                                </label>
                                <button
                                    type="button"
                                    class="panel-button secondary"
                                    disabled={image_export_crop_is_full}
                                    onclick={on_reset_image_crop}
                                >
                                    {"Reset Crop"}
                                </button>
                            </div>
                            {error_section}
                            {notice_section}
                            <div class="image-export-actions">
                                <button
                                    type="button"
                                    class="panel-button"
                                    onclick={on_save_image}
                                >
                                    {"Save to Folder…"}
                                </button>
                                <button
                                    type="button"
                                    class="panel-button secondary"
                                    onclick={on_copy_image}
                                >
                                    {"Copy to Clipboard"}
                                </button>
                                <button
                                    type="button"
                                    class="panel-button secondary"
                                    onclick={on_close_image_export.clone()}
                                >
                                    {"Cancel"}
                                </button>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
        }
    } else {
        html! {}
    };

    html! {
        <div class="app">
            <canvas
                id="canvas"
                ref={canvas_ref}
                onpointerdown={on_pointer_down}
                onpointermove={on_pointer_move.clone()}
                onpointerup={on_pointer_up.clone()}
                onpointercancel={on_pointer_up}
            >
            </canvas>
            <ToolBar
                mode={*mode}
                on_mode_change={on_mode_change}
                on_clear={on_clear}
            />
            <aside class="side-panel" aria-label="Style and CeTZ export">
                <section class="panel-section">
                    <h2 class="panel-title">{"Selection Style"}</h2>
                    {selection_section}
                    <div class="panel-group">
                        <div class="panel-group-title">{"Convex Polygon"}</div>
                        <button
                            type="button"
                            class="panel-button"
                            disabled={!can_make_convex_polygon}
                            title="Connect selected points around their convex hull (needs at least 3 non-collinear points)"
                            onclick={on_make_convex_polygon}
                        >
                            {"Make Convex Polygon"}
                        </button>
                        <p class="panel-note">
                            {"Connects the selected points in convex-hull order."}
                        </p>
                    </div>
                </section>
                <section class="panel-section">
                    <h2 class="panel-title">{"CeTZ Export"}</h2>
                    <p class="panel-note">
                        {"Copy or download the drawing as CeTZ/Typst code."}
                    </p>
                    <label class="field field-checkbox">
                        <input type="checkbox" data-field="export.include_grid" checked={*export_grid} onchange={on_export_grid_change} />
                        <span class="field-label">{"Include dashed grid"}</span>
                    </label>
                    <div class="export-actions">
                        <button type="button" class="panel-button" onclick={on_copy_export}>
                            {copy_label}
                        </button>
                        <button type="button" class="panel-button secondary" onclick={on_download_export}>
                            {"Download .typ"}
                        </button>
                    </div>
                    <pre class="export-code">{export_code}</pre>
                </section>
                <section class="panel-section">
                    <h2 class="panel-title">{"Image Export"}</h2>
                    <p class="panel-note">
                        {"Open a preview window to export the canvas as a PNG or JPG image."}
                    </p>
                    <div class="export-actions">
                        <button type="button" class="panel-button" onclick={on_open_image_export}>
                            {"Export Image…"}
                        </button>
                    </div>
                </section>
                <section class="panel-section">
                    <h2 class="panel-title">{"Import from CeTZ"}</h2>
                    <p class="panel-note">
                        {"Paste CeTZ/Typst code to load its points, lines, circles, styles, and labels. Importing replaces the current canvas (undo with Ctrl+Z)."}
                    </p>
                    <textarea
                        class="import-code"
                        data-field="import.code"
                        value={(*import_code).clone()}
                        placeholder={"Paste CeTZ/Typst code here, e.g. line(A, B, stroke: 2pt)"}
                        oninput={on_import_code_input}
                    />
                    <div class="export-actions">
                        <button
                            type="button"
                            class="panel-button"
                            disabled={!can_import}
                            onclick={on_import_code}
                        >
                            {"Import Code"}
                        </button>
                    </div>
                    {import_status_section}
                </section>
            </aside>
            {image_export_modal}
        </div>
    }
}

fn pointer_pos(canvas: &HtmlCanvasElement, event: &PointerEvent) -> (f32, f32) {
    let rect: DomRect = canvas.get_bounding_client_rect();
    let x = event.client_x() as f64 - rect.left();
    let y = event.client_y() as f64 - rect.top();
    (x as f32, y as f32)
}
