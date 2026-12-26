//! Canvas rendering for the editor background grid, shapes, overlays, and points.

use wasm_bindgen::{JsCast, JsValue};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

use crate::constants::*;
use crate::geometry::*;
use crate::models::{LineKind, Mode, Point, ShapeObj, ShapeStyle};
use crate::state::{Pending, Selection, SweepState};
use crate::style::{dash_values, hex_to_rgba, normalize_hex_color};

pub(crate) fn stroke_segment(ctx: &CanvasRenderingContext2d, p1: (f64, f64), p2: (f64, f64)) {
    ctx.begin_path();
    ctx.move_to(p1.0, p1.1);
    ctx.line_to(p2.0, p2.1);
    let _ = ctx.stroke();
}

pub(crate) fn stroke_infinite_line(
    ctx: &CanvasRenderingContext2d,
    origin: (f64, f64),
    direction: (f64, f64),
    width: f64,
    height: f64,
) {
    if let Some(((x1, y1), (x2, y2))) = clip_line_to_rect(
        origin.0,
        origin.1,
        origin.0 + direction.0,
        origin.1 + direction.1,
        width,
        height,
    ) {
        stroke_segment(ctx, (x1, y1), (x2, y2));
    }
}

pub(crate) fn apply_line_dash(ctx: &CanvasRenderingContext2d, values: &[f64]) {
    let array = js_sys::Array::new();
    for value in values {
        array.push(&JsValue::from_f64(*value));
    }
    let value: JsValue = array.into();
    let _ = ctx.set_line_dash(&value);
}

pub(crate) fn reset_stroke_context(ctx: &CanvasRenderingContext2d) {
    apply_line_dash(ctx, &[]);
    ctx.set_line_cap("butt");
    ctx.set_line_join("miter");
}

pub(crate) fn apply_shape_stroke(ctx: &CanvasRenderingContext2d, style: &ShapeStyle) {
    ctx.set_stroke_style_str(&hex_to_rgba(&style.stroke, style.opacity));
    ctx.set_line_width(style.thickness.max(0.1));
    apply_line_dash(ctx, &dash_values(&style.dash));
    ctx.set_line_cap(style.cap.as_str());
    ctx.set_line_join(style.join.as_str());
}

pub(crate) fn stroke_resolved_shape(
    ctx: &CanvasRenderingContext2d,
    resolved: ResolvedShape,
    width: f64,
    height: f64,
) {
    match resolved {
        ResolvedShape::Line {
            origin,
            direction,
            segment,
        } => match segment {
            Some((p1, p2)) => stroke_segment(ctx, p1, p2),
            None => stroke_infinite_line(ctx, origin, direction, width, height),
        },
        ResolvedShape::Circle { center, radius } => {
            ctx.begin_path();
            let _ = ctx.arc(center.0, center.1, radius, 0.0, std::f64::consts::TAU);
            let _ = ctx.stroke();
        }
    }
}

pub(crate) fn draw_dashed_grid(ctx: &CanvasRenderingContext2d, width: f64, height: f64) {
    ctx.set_stroke_style_str("rgba(100, 116, 139, 0.7)");
    ctx.set_line_width(1.25);
    apply_line_dash(ctx, &[5.0, 5.0]);
    ctx.set_line_cap("butt");
    ctx.set_line_join("miter");

    let mut x = GRID_SPACING;
    while x < width {
        ctx.begin_path();
        ctx.move_to(x, 0.0);
        ctx.line_to(x, height);
        let _ = ctx.stroke();
        x += GRID_SPACING;
    }

    let mut y = GRID_SPACING;
    while y < height {
        ctx.begin_path();
        ctx.move_to(0.0, y);
        ctx.line_to(width, y);
        let _ = ctx.stroke();
        y += GRID_SPACING;
    }

    reset_stroke_context(ctx);
}

pub(crate) fn draw_canvas(
    canvas: &HtmlCanvasElement,
    points: &[Option<Point>],
    shapes: &[Option<ShapeObj>],
    mode: Mode,
    pending: Pending,
    cursor: Option<(f32, f32)>,
    selection: &Selection,
    sweep: Option<SweepState>,
) {
    let Some(ctx) = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|ctx| ctx.dyn_into::<CanvasRenderingContext2d>().ok())
    else {
        return;
    };

    let width = canvas.client_width() as f64;
    let height = canvas.client_height() as f64;
    if width <= 0.0 || height <= 0.0 {
        return;
    }

    let dpr = web_sys::window()
        .map(|window| window.device_pixel_ratio())
        .unwrap_or(1.0)
        .max(1.0);
    let pixel_width = (width * dpr).round() as u32;
    let pixel_height = (height * dpr).round() as u32;

    if canvas.width() != pixel_width {
        canvas.set_width(pixel_width);
    }
    if canvas.height() != pixel_height {
        canvas.set_height(pixel_height);
    }
    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);

    ctx.set_fill_style_str("#f8fafc");
    let _ = ctx.fill_rect(0.0, 0.0, width, height);
    draw_dashed_grid(&ctx, width, height);

    // Draw committed shapes using their individual styles.
    for (index, maybe_shape) in shapes.iter().enumerate() {
        let Some(shape_obj) = maybe_shape else {
            continue;
        };
        let Some(resolved) = resolve_shape(shapes, points, index) else {
            continue;
        };
        let style = &shape_obj.style;
        let is_highlighted = selection.shapes.contains(&index) || pending.shape == Some(index);
        let show_shape = style.show_shape;

        if show_shape {
            if let ResolvedShape::Circle { center, radius } = resolved {
                if let Some(fill) = &style.fill {
                    ctx.set_fill_style_str(&hex_to_rgba(fill, style.fill_opacity));
                    ctx.begin_path();
                    let _ = ctx.arc(center.0, center.1, radius, 0.0, std::f64::consts::TAU);
                    let _ = ctx.fill();
                }
            }
        }

        if is_highlighted {
            ctx.set_stroke_style_str("rgba(245, 158, 11, 0.45)");
            ctx.set_line_width(style.thickness + 6.0);
            apply_line_dash(&ctx, &[]);
            ctx.set_line_cap("round");
            ctx.set_line_join("round");
            stroke_resolved_shape(&ctx, resolved, width, height);
        }

        if show_shape {
            apply_shape_stroke(&ctx, style);
            stroke_resolved_shape(&ctx, resolved, width, height);
            let label = shape_obj.name.trim();
            if !label.is_empty() {
                if let Some((label_x, label_y)) =
                    resolved_shape_label_position(resolved, width, height)
                {
                    ctx.set_font("12px system-ui, -apple-system, sans-serif");
                    ctx.set_text_align("center");
                    ctx.set_text_baseline("middle");
                    ctx.set_fill_style_str("#0f172a");
                    let _ = ctx.fill_text(label, label_x, label_y);
                }
            }
        }
    }
    reset_stroke_context(&ctx);

    // Draw a preview while a construction is waiting for its next input.
    ctx.set_stroke_style_str("#93c5fd");
    ctx.set_line_width(1.5);
    match mode {
        Mode::DrawLine(kind) => {
            if let (Some(start_index), Some((cursor_x, cursor_y))) = (pending.points[0], cursor) {
                if let Some(start) = point_at(points, start_index) {
                    let cursor_point = (cursor_x as f64, cursor_y as f64);
                    match kind {
                        LineKind::Segment => stroke_segment(&ctx, start, cursor_point),
                        LineKind::Line => {
                            if let Some(direction) =
                                normalize(cursor_point.0 - start.0, cursor_point.1 - start.1)
                            {
                                stroke_infinite_line(&ctx, start, direction, width, height);
                            }
                        }
                    }
                }
            }
        }
        Mode::PerpendicularBisector => {
            if let (Some(first_index), Some((cursor_x, cursor_y))) = (pending.points[0], cursor) {
                if let Some(p1) = point_at(points, first_index) {
                    let p2 = (cursor_x as f64, cursor_y as f64);
                    if let Some(direction) = normalize(p2.0 - p1.0, p2.1 - p1.1) {
                        let origin = ((p1.0 + p2.0) / 2.0, (p1.1 + p2.1) / 2.0);
                        stroke_infinite_line(
                            &ctx,
                            origin,
                            (-direction.1, direction.0),
                            width,
                            height,
                        );
                    }
                }
            }
        }
        Mode::Circle => {
            if let (Some(center_index), Some((cursor_x, cursor_y))) = (pending.points[0], cursor) {
                if let Some(center) = point_at(points, center_index) {
                    let radius = (cursor_x as f64 - center.0).hypot(cursor_y as f64 - center.1);
                    if radius > 1e-6 {
                        ctx.begin_path();
                        let _ = ctx.arc(center.0, center.1, radius, 0.0, std::f64::consts::TAU);
                        let _ = ctx.stroke();
                    }
                }
            }
        }
        Mode::ParallelLine | Mode::PerpendicularLine => {
            let is_parallel = mode == Mode::ParallelLine;
            if let (Some(reference), Some((cursor_x, cursor_y))) = (pending.shape, cursor) {
                if let Some(direction) =
                    resolve_shape(shapes, points, reference).and_then(resolve_line_direction)
                {
                    let direction = if is_parallel {
                        direction
                    } else {
                        (-direction.1, direction.0)
                    };
                    stroke_infinite_line(
                        &ctx,
                        (cursor_x as f64, cursor_y as f64),
                        direction,
                        width,
                        height,
                    );
                }
            } else if let (Some(point_index), Some((cursor_x, cursor_y))) =
                (pending.points[0], cursor)
            {
                if let Some(point) = point_at(points, point_index) {
                    if let Some(reference) = find_line_shape(
                        shapes,
                        points,
                        cursor_x as f64,
                        cursor_y as f64,
                        SHAPE_HIT_RADIUS,
                    ) {
                        if let Some(direction) = resolve_shape(shapes, points, reference)
                            .and_then(resolve_line_direction)
                        {
                            let direction = if is_parallel {
                                direction
                            } else {
                                (-direction.1, direction.0)
                            };
                            stroke_infinite_line(&ctx, point, direction, width, height);
                        }
                    }
                }
            }
        }
        _ => {}
    }

    // Draw the sweep-selection rectangle.
    if let Some(current_sweep) = sweep {
        let min_x = current_sweep.start.0.min(current_sweep.current.0) as f64;
        let max_x = current_sweep.start.0.max(current_sweep.current.0) as f64;
        let min_y = current_sweep.start.1.min(current_sweep.current.1) as f64;
        let max_y = current_sweep.start.1.max(current_sweep.current.1) as f64;
        ctx.set_fill_style_str("rgba(37, 99, 235, 0.12)");
        let _ = ctx.fill_rect(min_x, min_y, max_x - min_x, max_y - min_y);
        ctx.set_stroke_style_str("#2563eb");
        ctx.set_line_width(1.0);
        let _ = ctx.stroke_rect(min_x, min_y, max_x - min_x, max_y - min_y);
    }

    // Draw the snapping indicator in Add Point mode.
    if mode == Mode::AddPoint {
        if let Some((cursor_x, cursor_y)) = cursor {
            if let Some((snap_x, snap_y)) =
                add_point_snap_target(points, shapes, cursor_x, cursor_y)
            {
                ctx.begin_path();
                let _ = ctx.arc(
                    snap_x,
                    snap_y,
                    POINT_RADIUS + 4.0,
                    0.0,
                    std::f64::consts::TAU,
                );
                ctx.set_stroke_style_str("#f59e0b");
                ctx.set_line_width(2.0);
                let _ = ctx.stroke();
            }
        }
    }

    // Show when a construction cursor snaps to an existing point or intersection.
    if is_construction_point_stage(mode, pending) {
        if let Some((cursor_x, cursor_y)) = cursor {
            let snap_target = find_point(points, cursor_x, cursor_y, 0.5)
                .and_then(|index| point_at(points, index))
                .or_else(|| {
                    shape_intersection_target(shapes, points, cursor_x as f64, cursor_y as f64, 0.5)
                });
            if let Some((snap_x, snap_y)) = snap_target {
                ctx.begin_path();
                let _ = ctx.arc(
                    snap_x,
                    snap_y,
                    POINT_RADIUS + 4.0,
                    0.0,
                    std::f64::consts::TAU,
                );
                ctx.set_stroke_style_str("#f59e0b");
                ctx.set_line_width(2.0);
                let _ = ctx.stroke();
            }
        }
    }

    // Draw points on top of shapes.
    ctx.set_font("12px system-ui, -apple-system, sans-serif");
    ctx.set_text_align("center");
    ctx.set_text_baseline("middle");
    for (index, maybe_point) in points.iter().enumerate() {
        let Some(point) = maybe_point else {
            continue;
        };
        let is_selected = selection.points.contains(&index);
        let is_active = pending
            .points
            .iter()
            .any(|selected| *selected == Some(index));
        let radius = point.style.radius.max(1.0);

        if is_selected || is_active {
            ctx.begin_path();
            let _ = ctx.arc(
                point.x as f64,
                point.y as f64,
                radius + 3.5,
                0.0,
                std::f64::consts::TAU,
            );
            ctx.set_stroke_style_str(if is_selected { "#f59e0b" } else { "#93c5fd" });
            ctx.set_line_width(2.0);
            let _ = ctx.stroke();
        }

        if point.style.show_point {
            ctx.begin_path();
            let _ = ctx.arc(
                point.x as f64,
                point.y as f64,
                radius,
                0.0,
                std::f64::consts::TAU,
            );
            ctx.set_fill_style_str(&normalize_hex_color(&point.style.color));
            let _ = ctx.fill();
        }

        if point.style.show_label && !point.name.trim().is_empty() {
            let (label_x, label_y) = point_label_center(
                point.x as f64,
                point.y as f64,
                radius,
                point.style.label_position,
                &point.name,
            );
            ctx.set_fill_style_str("#0f172a");
            let _ = ctx.fill_text(&point.name, label_x, label_y);
        }
    }

    // Draw the selection bounding box and its bottom-right scale handle.
    if mode == Mode::Select {
        if let Some(selection_box) = selection_box(points, shapes, selection) {
            ctx.set_stroke_style_str("rgba(37, 99, 235, 0.55)");
            ctx.set_line_width(1.0);
            apply_line_dash(&ctx, &[4.0, 4.0]);
            let _ = ctx.stroke_rect(
                selection_box.min_x as f64,
                selection_box.min_y as f64,
                (selection_box.max_x - selection_box.min_x) as f64,
                (selection_box.max_y - selection_box.min_y) as f64,
            );
            apply_line_dash(&ctx, &[]);

            let half = SCALE_HANDLE_SIZE as f64 / 2.0;
            let handle_x = selection_box.handle.0 as f64 - half;
            let handle_y = selection_box.handle.1 as f64 - half;
            ctx.set_fill_style_str("#ffffff");
            let _ = ctx.fill_rect(
                handle_x,
                handle_y,
                SCALE_HANDLE_SIZE as f64,
                SCALE_HANDLE_SIZE as f64,
            );
            ctx.set_stroke_style_str("#2563eb");
            ctx.set_line_width(1.5);
            let _ = ctx.stroke_rect(
                handle_x,
                handle_y,
                SCALE_HANDLE_SIZE as f64,
                SCALE_HANDLE_SIZE as f64,
            );
        }
    }
}
