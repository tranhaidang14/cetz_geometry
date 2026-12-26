//! Pure geometry, snapping, hit-testing, selection bounds, and clipping helpers.

use std::collections::BTreeSet;

use crate::constants::{POINT_HIT_RADIUS, SELECTION_BOX_PADDING, SNAP_RADIUS};
use crate::models::{LabelPosition, Mode, Point, Shape, ShapeObj};
use crate::state::{Pending, Selection, SelectionBox};

pub(crate) fn convex_hull_indices(
    points: &[Option<Point>],
    selected: &BTreeSet<usize>,
) -> Vec<usize> {
    let mut entries: Vec<(usize, f64, f64)> = selected
        .iter()
        .filter_map(|&index| {
            let point = points.get(index)?.as_ref()?;
            Some((index, point.x as f64, point.y as f64))
        })
        .collect();
    entries.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.total_cmp(&b.2)));
    entries.dedup_by(|a, b| (a.1 - b.1).abs() <= 1e-6 && (a.2 - b.2).abs() <= 1e-6);
    if entries.len() < 3 {
        return Vec::new();
    }

    fn cross(origin: &(usize, f64, f64), a: &(usize, f64, f64), b: &(usize, f64, f64)) -> f64 {
        (a.1 - origin.1) * (b.2 - origin.2) - (a.2 - origin.2) * (b.1 - origin.1)
    }

    let mut lower: Vec<(usize, f64, f64)> = Vec::new();
    for point in &entries {
        while lower.len() >= 2
            && cross(&lower[lower.len() - 2], &lower[lower.len() - 1], point) <= 1e-6
        {
            lower.pop();
        }
        lower.push(*point);
    }

    let mut upper: Vec<(usize, f64, f64)> = Vec::new();
    for point in entries.iter().rev() {
        while upper.len() >= 2
            && cross(&upper[upper.len() - 2], &upper[upper.len() - 1], point) <= 1e-6
        {
            upper.pop();
        }
        upper.push(*point);
    }

    lower.pop();
    upper.pop();
    lower.extend(upper);
    if lower.len() < 3 {
        Vec::new()
    } else {
        lower.into_iter().map(|(index, _, _)| index).collect()
    }
}

pub(crate) fn is_construction_point_stage(mode: Mode, pending: Pending) -> bool {
    match mode {
        Mode::DrawLine(_) | Mode::PerpendicularBisector | Mode::Circle => {
            pending.points[0].is_some()
        }
        Mode::ParallelLine | Mode::PerpendicularLine => pending.shape.is_some(),
        _ => false,
    }
}

pub(crate) fn snap_cursor_to_point(
    points: &[Option<Point>],
    shapes: &[Option<ShapeObj>],
    x: f32,
    y: f32,
) -> (f32, f32) {
    if let Some(index) = find_point(points, x, y, SNAP_RADIUS as f32) {
        if let Some(Some(point)) = points.get(index) {
            return (point.x, point.y);
        }
    }
    if let Some((intersection_x, intersection_y)) =
        shape_intersection_target(shapes, points, x as f64, y as f64, SNAP_RADIUS)
    {
        return (intersection_x as f32, intersection_y as f32);
    }
    (x, y)
}

pub(crate) fn find_point(points: &[Option<Point>], x: f32, y: f32, radius: f32) -> Option<usize> {
    let radius_sq = radius * radius;
    points
        .iter()
        .enumerate()
        .filter_map(|(index, point)| {
            let point = point.as_ref()?;
            let dx = point.x - x;
            let dy = point.y - y;
            let distance_sq = dx * dx + dy * dy;
            (distance_sq <= radius_sq).then_some((index, distance_sq))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, _)| index)
}

#[derive(Clone, Copy)]
pub(crate) enum ResolvedShape {
    Line {
        origin: (f64, f64),
        direction: (f64, f64),
        segment: Option<((f64, f64), (f64, f64))>,
    },
    Circle {
        center: (f64, f64),
        radius: f64,
    },
}

pub(crate) fn normalize(dx: f64, dy: f64) -> Option<(f64, f64)> {
    let length = (dx * dx + dy * dy).sqrt();
    if length < 1e-9 {
        None
    } else {
        Some((dx / length, dy / length))
    }
}

pub(crate) fn point_at(points: &[Option<Point>], index: usize) -> Option<(f64, f64)> {
    points
        .get(index)?
        .as_ref()
        .map(|point| (point.x as f64, point.y as f64))
}

pub(crate) fn resolve_line_direction(resolved: ResolvedShape) -> Option<(f64, f64)> {
    match resolved {
        ResolvedShape::Line { direction, .. } => Some(direction),
        ResolvedShape::Circle { .. } => None,
    }
}

pub(crate) fn resolve_shape(
    shapes: &[Option<ShapeObj>],
    points: &[Option<Point>],
    index: usize,
) -> Option<ResolvedShape> {
    let shape = shapes.get(index)?.as_ref()?.shape;
    match shape {
        Shape::Line { a, b } => {
            let p1 = point_at(points, a)?;
            let p2 = point_at(points, b)?;
            let direction = normalize(p2.0 - p1.0, p2.1 - p1.1)?;
            Some(ResolvedShape::Line {
                origin: p1,
                direction,
                segment: None,
            })
        }
        Shape::Segment { a, b } => {
            let p1 = point_at(points, a)?;
            let p2 = point_at(points, b)?;
            let direction = normalize(p2.0 - p1.0, p2.1 - p1.1)?;
            Some(ResolvedShape::Line {
                origin: p1,
                direction,
                segment: Some((p1, p2)),
            })
        }
        Shape::Parallel { point, reference } => {
            let origin = point_at(points, point)?;
            let direction = resolve_line_direction(resolve_shape(shapes, points, reference)?)?;
            Some(ResolvedShape::Line {
                origin,
                direction,
                segment: None,
            })
        }
        Shape::Perpendicular { point, reference } => {
            let origin = point_at(points, point)?;
            let reference_direction =
                resolve_line_direction(resolve_shape(shapes, points, reference)?)?;
            let direction = (-reference_direction.1, reference_direction.0);
            Some(ResolvedShape::Line {
                origin,
                direction,
                segment: None,
            })
        }
        Shape::PerpendicularBisector { a, b } => {
            let p1 = point_at(points, a)?;
            let p2 = point_at(points, b)?;
            let direction = normalize(p2.0 - p1.0, p2.1 - p1.1)?;
            Some(ResolvedShape::Line {
                origin: ((p1.0 + p2.0) / 2.0, (p1.1 + p2.1) / 2.0),
                direction: (-direction.1, direction.0),
                segment: None,
            })
        }
        Shape::AngleBisector { a, vertex, b } => {
            let pa = point_at(points, a)?;
            let pv = point_at(points, vertex)?;
            let pb = point_at(points, b)?;
            let u1 = normalize(pa.0 - pv.0, pa.1 - pv.1)?;
            let u2 = normalize(pb.0 - pv.0, pb.1 - pv.1)?;
            let direction = normalize(u1.0 + u2.0, u1.1 + u2.1)?;
            Some(ResolvedShape::Line {
                origin: pv,
                direction,
                segment: None,
            })
        }
        Shape::Circle { center, through } => {
            let center = point_at(points, center)?;
            let through = point_at(points, through)?;
            let radius = (through.0 - center.0).hypot(through.1 - center.1);
            if radius < 1e-9 {
                return None;
            }
            Some(ResolvedShape::Circle { center, radius })
        }
    }
}

pub(crate) fn find_shape_filtered(
    shapes: &[Option<ShapeObj>],
    points: &[Option<Point>],
    x: f64,
    y: f64,
    radius: f32,
    lines_only: bool,
) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for index in 0..shapes.len() {
        let Some(resolved) = resolve_shape(shapes, points, index) else {
            continue;
        };
        let distance = match resolved {
            ResolvedShape::Line {
                origin,
                direction,
                segment,
            } => match segment {
                Some((p1, p2)) => point_to_segment_distance((x, y), p1, p2),
                None => point_to_line_distance((x, y), origin, direction),
            },
            ResolvedShape::Circle { center, radius } => {
                if lines_only {
                    continue;
                }
                let center_distance = (x - center.0).hypot(y - center.1);
                (center_distance - radius).abs()
            }
        };
        if distance <= radius as f64
            && best.is_none_or(|(_, best_distance)| distance < best_distance)
        {
            best = Some((index, distance));
        }
    }
    best.map(|(index, _)| index)
}

pub(crate) fn find_shape(
    shapes: &[Option<ShapeObj>],
    points: &[Option<Point>],
    x: f64,
    y: f64,
    radius: f32,
) -> Option<usize> {
    find_shape_filtered(shapes, points, x, y, radius, false)
}

pub(crate) fn find_line_shape(
    shapes: &[Option<ShapeObj>],
    points: &[Option<Point>],
    x: f64,
    y: f64,
    radius: f32,
) -> Option<usize> {
    find_shape_filtered(shapes, points, x, y, radius, true)
}

pub(crate) fn project_point_to_line(
    point: (f64, f64),
    origin: (f64, f64),
    direction: (f64, f64),
) -> ((f64, f64), f64) {
    let t = (point.0 - origin.0) * direction.0 + (point.1 - origin.1) * direction.1;
    let projected = (origin.0 + t * direction.0, origin.1 + t * direction.1);
    let distance = (point.0 - projected.0).hypot(point.1 - projected.1);
    (projected, distance)
}

pub(crate) fn project_point_to_segment(
    point: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
) -> ((f64, f64), f64) {
    let dx = p2.0 - p1.0;
    let dy = p2.1 - p1.1;
    let length_sq = dx * dx + dy * dy;
    let t = if length_sq < 1e-12 {
        0.0
    } else {
        (((point.0 - p1.0) * dx + (point.1 - p1.1) * dy) / length_sq).clamp(0.0, 1.0)
    };
    let projected = (p1.0 + t * dx, p1.1 + t * dy);
    let distance = (point.0 - projected.0).hypot(point.1 - projected.1);
    (projected, distance)
}

pub(crate) fn project_point_to_circle(
    point: (f64, f64),
    center: (f64, f64),
    radius: f64,
) -> ((f64, f64), f64) {
    let dx = point.0 - center.0;
    let dy = point.1 - center.1;
    let length = dx.hypot(dy);
    let (ux, uy) = if length < 1e-12 {
        (1.0, 0.0)
    } else {
        (dx / length, dy / length)
    };
    let projected = (center.0 + ux * radius, center.1 + uy * radius);
    let distance = (point.0 - projected.0).hypot(point.1 - projected.1);
    (projected, distance)
}

pub(crate) fn point_to_line_distance(
    point: (f64, f64),
    origin: (f64, f64),
    direction: (f64, f64),
) -> f64 {
    project_point_to_line(point, origin, direction).1
}

pub(crate) fn point_to_segment_distance(point: (f64, f64), p1: (f64, f64), p2: (f64, f64)) -> f64 {
    project_point_to_segment(point, p1, p2).1
}

pub(crate) fn snap_to_shapes(
    shapes: &[Option<ShapeObj>],
    points: &[Option<Point>],
    x: f64,
    y: f64,
    max_distance: f64,
) -> Option<(f64, f64)> {
    let mut best: Option<((f64, f64), f64)> = None;
    for index in 0..shapes.len() {
        let Some(resolved) = resolve_shape(shapes, points, index) else {
            continue;
        };
        let (projected, distance) = match resolved {
            ResolvedShape::Line {
                origin,
                direction,
                segment,
            } => match segment {
                Some((p1, p2)) => project_point_to_segment((x, y), p1, p2),
                None => project_point_to_line((x, y), origin, direction),
            },
            ResolvedShape::Circle { center, radius } => {
                project_point_to_circle((x, y), center, radius)
            }
        };
        if distance <= max_distance
            && best.is_none_or(|(_, best_distance)| distance < best_distance)
        {
            best = Some((projected, distance));
        }
    }
    best.map(|(projected, _)| projected)
}

pub(crate) fn resolved_line_params(
    resolved: ResolvedShape,
) -> Option<((f64, f64), (f64, f64), bool)> {
    match resolved {
        ResolvedShape::Line {
            origin,
            direction,
            segment,
        } => match segment {
            Some((p1, p2)) => Some((p1, (p2.0 - p1.0, p2.1 - p1.1), true)),
            None => Some((origin, direction, false)),
        },
        ResolvedShape::Circle { .. } => None,
    }
}

pub(crate) fn cross2(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

pub(crate) fn line_line_intersections(
    first: ResolvedShape,
    second: ResolvedShape,
) -> Vec<(f64, f64)> {
    let (p, r, first_is_segment) = match resolved_line_params(first) {
        Some(value) => value,
        None => return Vec::new(),
    };
    let (q, s, second_is_segment) = match resolved_line_params(second) {
        Some(value) => value,
        None => return Vec::new(),
    };
    let denom = cross2(r, s);
    if denom.abs() <= 1e-9 {
        return Vec::new();
    }
    let qp = (q.0 - p.0, q.1 - p.1);
    let t = cross2(qp, s) / denom;
    let u = cross2(qp, r) / denom;
    let eps = 1e-7;
    if first_is_segment && (t < -eps || t > 1.0 + eps) {
        return Vec::new();
    }
    if second_is_segment && (u < -eps || u > 1.0 + eps) {
        return Vec::new();
    }
    let t = if first_is_segment {
        t.clamp(0.0, 1.0)
    } else {
        t
    };
    vec![(p.0 + t * r.0, p.1 + t * r.1)]
}

pub(crate) fn line_circle_intersections(
    line: ResolvedShape,
    center: (f64, f64),
    radius: f64,
) -> Vec<(f64, f64)> {
    let (p, r, is_segment) = match resolved_line_params(line) {
        Some(value) => value,
        None => return Vec::new(),
    };
    let a = r.0 * r.0 + r.1 * r.1;
    if a <= 1e-12 {
        return Vec::new();
    }
    let oc = (p.0 - center.0, p.1 - center.1);
    let b = 2.0 * (oc.0 * r.0 + oc.1 * r.1);
    let c = oc.0 * oc.0 + oc.1 * oc.1 - radius * radius;
    let discriminant = b * b - 4.0 * a * c;
    if discriminant < -1e-6 {
        return Vec::new();
    }
    let sqrt_discriminant = discriminant.max(0.0).sqrt();
    let roots = if sqrt_discriminant <= 1e-7 {
        vec![-b / (2.0 * a)]
    } else {
        vec![
            (-b - sqrt_discriminant) / (2.0 * a),
            (-b + sqrt_discriminant) / (2.0 * a),
        ]
    };

    let eps = 1e-7;
    let mut result = Vec::new();
    for t in roots {
        let t = if is_segment {
            if t < -eps || t > 1.0 + eps {
                continue;
            }
            t.clamp(0.0, 1.0)
        } else {
            t
        };
        let point = (p.0 + t * r.0, p.1 + t * r.1);
        if result.iter().all(|existing: &(f64, f64)| {
            (existing.0 - point.0).abs() > 1e-5 || (existing.1 - point.1).abs() > 1e-5
        }) {
            result.push(point);
        }
    }
    result
}

pub(crate) fn circle_circle_intersections(
    first_center: (f64, f64),
    first_radius: f64,
    second_center: (f64, f64),
    second_radius: f64,
) -> Vec<(f64, f64)> {
    let dx = second_center.0 - first_center.0;
    let dy = second_center.1 - first_center.1;
    let distance = (dx * dx + dy * dy).sqrt();
    if distance <= 1e-9
        || distance > first_radius + second_radius + 1e-6
        || distance < (first_radius - second_radius).abs() - 1e-6
    {
        return Vec::new();
    }
    let along = (first_radius * first_radius - second_radius * second_radius + distance * distance)
        / (2.0 * distance);
    let height_sq = first_radius * first_radius - along * along;
    if height_sq < -1e-6 {
        return Vec::new();
    }
    let height = height_sq.max(0.0).sqrt();
    let ux = dx / distance;
    let uy = dy / distance;
    let base = (first_center.0 + along * ux, first_center.1 + along * uy);
    if height <= 1e-7 {
        vec![base]
    } else {
        let offset_x = -uy * height;
        let offset_y = ux * height;
        vec![
            (base.0 + offset_x, base.1 + offset_y),
            (base.0 - offset_x, base.1 - offset_y),
        ]
    }
}

pub(crate) fn resolved_shape_intersections(
    first: ResolvedShape,
    second: ResolvedShape,
) -> Vec<(f64, f64)> {
    match (first, second) {
        (ResolvedShape::Line { .. }, ResolvedShape::Line { .. }) => {
            line_line_intersections(first, second)
        }
        (ResolvedShape::Line { .. }, ResolvedShape::Circle { center, radius }) => {
            line_circle_intersections(first, center, radius)
        }
        (ResolvedShape::Circle { center, radius }, ResolvedShape::Line { .. }) => {
            line_circle_intersections(second, center, radius)
        }
        (
            ResolvedShape::Circle {
                center: first_center,
                radius: first_radius,
            },
            ResolvedShape::Circle {
                center: second_center,
                radius: second_radius,
            },
        ) => circle_circle_intersections(first_center, first_radius, second_center, second_radius),
    }
}

pub(crate) fn shape_intersection_target(
    shapes: &[Option<ShapeObj>],
    points: &[Option<Point>],
    x: f64,
    y: f64,
    max_distance: f64,
) -> Option<(f64, f64)> {
    let mut resolved_shapes = Vec::new();
    for index in 0..shapes.len() {
        if let Some(resolved) = resolve_shape(shapes, points, index) {
            resolved_shapes.push(resolved);
        }
    }
    if resolved_shapes.len() < 2 {
        return None;
    }

    let max_distance_sq = max_distance * max_distance;
    let mut best: Option<((f64, f64), f64)> = None;
    for i in 0..resolved_shapes.len() {
        for j in (i + 1)..resolved_shapes.len() {
            for point in resolved_shape_intersections(resolved_shapes[i], resolved_shapes[j]) {
                let dx = point.0 - x;
                let dy = point.1 - y;
                let distance_sq = dx * dx + dy * dy;
                if distance_sq <= max_distance_sq
                    && best.is_none_or(|(_, best_distance)| distance_sq < best_distance)
                {
                    best = Some((point, distance_sq));
                }
            }
        }
    }
    best.map(|(point, _)| point)
}

pub(crate) fn add_point_snap_target(
    points: &[Option<Point>],
    shapes: &[Option<ShapeObj>],
    x: f32,
    y: f32,
) -> Option<(f64, f64)> {
    if let Some(index) = find_point(points, x, y, POINT_HIT_RADIUS) {
        return point_at(points, index);
    }
    if let Some(target) = shape_intersection_target(shapes, points, x as f64, y as f64, SNAP_RADIUS)
    {
        return Some(target);
    }
    snap_to_shapes(shapes, points, x as f64, y as f64, SNAP_RADIUS)
}

pub(crate) fn collect_shape_points(
    shapes: &[Option<ShapeObj>],
    index: usize,
    affected: &mut BTreeSet<usize>,
) {
    let Some(Some(shape_obj)) = shapes.get(index) else {
        return;
    };
    match shape_obj.shape {
        Shape::Line { a, b } | Shape::Segment { a, b } | Shape::PerpendicularBisector { a, b } => {
            affected.insert(a);
            affected.insert(b);
        }
        Shape::Parallel { point, reference } | Shape::Perpendicular { point, reference } => {
            affected.insert(point);
            collect_shape_points(shapes, reference, affected);
        }
        Shape::AngleBisector { a, vertex, b } => {
            affected.insert(a);
            affected.insert(vertex);
            affected.insert(b);
        }
        Shape::Circle { center, through } => {
            affected.insert(center);
            affected.insert(through);
        }
    }
}

pub(crate) fn affected_selected_points(
    selection: &Selection,
    shapes: &[Option<ShapeObj>],
) -> BTreeSet<usize> {
    let mut affected = selection.points.clone();
    for &shape_index in &selection.shapes {
        collect_shape_points(shapes, shape_index, &mut affected);
    }
    affected
}

pub(crate) fn selection_box(
    points: &[Option<Point>],
    shapes: &[Option<ShapeObj>],
    selection: &Selection,
) -> Option<SelectionBox> {
    if selection.is_empty() {
        return None;
    }
    let affected = affected_selected_points(selection, shapes);
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for index in affected {
        let Some(Some(point)) = points.get(index) else {
            continue;
        };
        min_x = min_x.min(point.x);
        min_y = min_y.min(point.y);
        max_x = max_x.max(point.x);
        max_y = max_y.max(point.y);
    }
    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        return None;
    }
    let center = ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
    let box_min_x = min_x - SELECTION_BOX_PADDING;
    let box_min_y = min_y - SELECTION_BOX_PADDING;
    let box_max_x = max_x + SELECTION_BOX_PADDING;
    let box_max_y = max_y + SELECTION_BOX_PADDING;
    Some(SelectionBox {
        min_x: box_min_x,
        min_y: box_min_y,
        max_x: box_max_x,
        max_y: box_max_y,
        center,
        handle: (box_max_x, box_max_y),
    })
}

pub(crate) fn select_in_rect(
    points: &[Option<Point>],
    shapes: &[Option<ShapeObj>],
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> Selection {
    let mut result = Selection::default();

    for (index, point) in points.iter().enumerate() {
        let Some(point) = point else {
            continue;
        };
        let x = point.x as f64;
        let y = point.y as f64;
        if x >= min_x && x <= max_x && y >= min_y && y <= max_y {
            result.points.insert(index);
        }
    }

    for index in 0..shapes.len() {
        let Some(resolved) = resolve_shape(shapes, points, index) else {
            continue;
        };
        let intersects = match resolved {
            ResolvedShape::Line {
                origin,
                direction,
                segment,
            } => match segment {
                Some((p1, p2)) => {
                    clip_line_to_bounds(p1.0, p1.1, p2.0, p2.1, min_x, min_y, max_x, max_y, false)
                        .is_some()
                }
                None => clip_line_to_bounds(
                    origin.0,
                    origin.1,
                    origin.0 + direction.0,
                    origin.1 + direction.1,
                    min_x,
                    min_y,
                    max_x,
                    max_y,
                    true,
                )
                .is_some(),
            },
            ResolvedShape::Circle { center, radius } => {
                circle_intersects_rect(center, radius, min_x, min_y, max_x, max_y)
            }
        };
        if intersects {
            result.shapes.insert(index);
        }
    }

    result
}

pub(crate) fn circle_intersects_rect(
    center: (f64, f64),
    radius: f64,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> bool {
    let nearest_x = center.0.clamp(min_x, max_x);
    let nearest_y = center.1.clamp(min_y, max_y);
    let min_distance = (center.0 - nearest_x).hypot(center.1 - nearest_y);
    let max_distance = [
        (min_x, min_y),
        (min_x, max_y),
        (max_x, min_y),
        (max_x, max_y),
    ]
    .into_iter()
    .map(|corner| (center.0 - corner.0).hypot(center.1 - corner.1))
    .fold(0.0_f64, f64::max);
    min_distance <= radius && radius <= max_distance
}

pub(crate) fn clip_line_to_bounds(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    infinite: bool,
) -> Option<((f64, f64), (f64, f64))> {
    let dx = x2 - x1;
    let dy = y2 - y1;
    if dx.abs() < f64::EPSILON && dy.abs() < f64::EPSILON {
        let inside = x1 >= min_x && x1 <= max_x && y1 >= min_y && y1 <= max_y;
        return inside.then_some(((x1, y1), (x1, y1)));
    }

    let (mut t0, mut t1) = if infinite {
        (f64::NEG_INFINITY, f64::INFINITY)
    } else {
        (0.0_f64, 1.0_f64)
    };
    let edges = [
        (-dx, x1 - min_x),
        (dx, max_x - x1),
        (-dy, y1 - min_y),
        (dy, max_y - y1),
    ];

    for (p, q) in edges {
        if p.abs() < 1e-12 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return None;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }

    if t0 > t1 {
        return None;
    }
    if infinite && (!t0.is_finite() || !t1.is_finite()) {
        return None;
    }

    Some(((x1 + t0 * dx, y1 + t0 * dy), (x1 + t1 * dx, y1 + t1 * dy)))
}

/// Clips the infinite line through `(x1, y1)` and `(x2, y2)` to the canvas rectangle.

pub(crate) fn clip_line_to_rect(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    width: f64,
    height: f64,
) -> Option<((f64, f64), (f64, f64))> {
    clip_line_to_bounds(x1, y1, x2, y2, 0.0, 0.0, width, height, true)
}

pub(crate) fn point_label_center(
    x: f64,
    y: f64,
    radius: f64,
    position: LabelPosition,
    label: &str,
) -> (f64, f64) {
    let half_width = (label.chars().count() as f64 * 3.6).max(3.0);
    let half_height = 6.0;
    let gap = 4.0;
    let dx = radius + gap + half_width;
    let dy = radius + gap + half_height;
    match position {
        LabelPosition::North => (x, y - dy),
        LabelPosition::NorthEast => (x + dx, y - dy),
        LabelPosition::East => (x + dx, y),
        LabelPosition::SouthEast => (x + dx, y + dy),
        LabelPosition::South => (x, y + dy),
        LabelPosition::SouthWest => (x - dx, y + dy),
        LabelPosition::West => (x - dx, y),
        LabelPosition::NorthWest => (x - dx, y - dy),
    }
}

pub(crate) fn resolved_shape_label_position(
    resolved: ResolvedShape,
    width: f64,
    height: f64,
) -> Option<(f64, f64)> {
    match resolved {
        ResolvedShape::Line {
            origin,
            direction,
            segment,
        } => {
            let (p1, p2) = match segment {
                Some((p1, p2)) => (p1, p2),
                None => clip_line_to_rect(
                    origin.0,
                    origin.1,
                    origin.0 + direction.0,
                    origin.1 + direction.1,
                    width,
                    height,
                )?,
            };
            let dx = p2.0 - p1.0;
            let dy = p2.1 - p1.1;
            let length = (dx * dx + dy * dy).sqrt();
            if length < 1e-6 {
                return None;
            }
            let mid_x = (p1.0 + p2.0) / 2.0;
            let mid_y = (p1.1 + p2.1) / 2.0;
            let offset = 12.0;
            Some((
                mid_x + (dy / length) * offset,
                mid_y - (dx / length) * offset,
            ))
        }
        ResolvedShape::Circle { center, radius } => {
            let diagonal = std::f64::consts::FRAC_1_SQRT_2;
            let offset = radius + 10.0;
            Some((center.0 + offset * diagonal, center.1 - offset * diagonal))
        }
    }
}
