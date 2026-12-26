//! CeTZ/Typst code generation for the drawing and optional bounded grid.

use std::collections::{BTreeMap, BTreeSet};

use crate::constants::{EXPORT_PX_PER_UNIT, GRID_SPACING};
use crate::geometry::{
    ResolvedShape, clip_line_to_rect, point_label_center, resolve_shape,
    resolved_shape_label_position,
};
use crate::models::{
    DashStyle, LabelPosition, LineCap, LineJoin, Point, Shape, ShapeObj, ShapeStyle,
};
use crate::style::{format_number, normalize_hex_color};

pub(crate) fn is_cetz_reserved(name: &str) -> bool {
    matches!(
        name,
        "line"
            | "circle"
            | "content"
            | "arc"
            | "path"
            | "rect"
            | "place"
            | "grid"
            | "draw"
            | "cetz"
            | "stroke"
            | "fill"
            | "canvas"
            | "set-style"
    )
}

pub(crate) fn sanitize_point_identifier(
    name: &str,
    fallback: &str,
    used: &mut BTreeSet<String>,
) -> String {
    let mut base = String::new();
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            base.push(ch);
        } else if ch == ' ' || ch == '-' {
            base.push('_');
        }
    }
    if base.is_empty() {
        base = fallback.to_string();
    }
    if base.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        base.insert(0, '_');
    }
    if is_cetz_reserved(&base) {
        base.push_str("_pt");
    }

    let mut candidate = base.clone();
    let mut suffix = 2;
    while !used.insert(candidate.clone()) {
        candidate = format!("{}_{}", base, suffix);
        suffix += 1;
    }
    candidate
}

pub(crate) fn cetz_color(color: &str, opacity: f64) -> String {
    let hex = normalize_hex_color(color);
    let base = match hex.as_str() {
        "#000000" => "black".to_string(),
        "#ffffff" => "white".to_string(),
        _ => format!("rgb(\"{}\")", hex),
    };
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity < 0.999 {
        format!(
            "{}.transparentize({}%)",
            base,
            format_number((1.0 - opacity) * 100.0)
        )
    } else {
        base
    }
}

pub(crate) fn cetz_dash(dash: &DashStyle) -> String {
    match dash {
        DashStyle::Solid => "none".to_string(),
        DashStyle::Dashed => "\"dashed\"".to_string(),
        DashStyle::Dotted => "\"dotted\"".to_string(),
        DashStyle::DashDotted => "\"dash-dotted\"".to_string(),
        DashStyle::Custom(values) => {
            let values: Vec<String> = values
                .iter()
                .filter(|value| **value > 0.0)
                .map(|value| format!("{}pt", format_number(*value)))
                .collect();
            if values.is_empty() {
                "none".to_string()
            } else {
                format!("({})", values.join(", "))
            }
        }
    }
}

pub(crate) fn cetz_stroke(style: &ShapeStyle) -> String {
    let thickness = format!("{}pt", format_number(style.thickness.max(0.1)));
    let custom_paint =
        normalize_hex_color(&style.stroke) != "#000000" || (style.opacity - 1.0).abs() > 1e-4;
    let custom_dash = !matches!(style.dash, DashStyle::Solid);
    let custom_cap = style.cap != LineCap::Butt;
    let custom_join = style.join != LineJoin::Miter;
    if !custom_paint && !custom_dash && !custom_cap && !custom_join {
        return thickness;
    }

    let mut parts = Vec::new();
    if custom_paint {
        parts.push(format!(
            "paint: {}",
            cetz_color(&style.stroke, style.opacity)
        ));
    }
    parts.push(format!("thickness: {}", thickness));
    if custom_dash {
        parts.push(format!("dash: {}", cetz_dash(&style.dash)));
    }
    if custom_cap {
        parts.push(format!("cap: \"{}\"", style.cap.as_str()));
    }
    if custom_join {
        parts.push(format!("join: \"{}\"", style.join.as_str()));
    }
    format!("({})", parts.join(", "))
}

pub(crate) fn export_units(pixels: f64) -> f64 {
    pixels / EXPORT_PX_PER_UNIT
}

pub(crate) fn cetz_pair(x: f64, y: f64) -> String {
    format!("({}, {})", format_number(x), format_number(y))
}

pub(crate) fn cetz_point_pair(x: f64, y: f64) -> String {
    cetz_pair(export_units(x), export_units(-y))
}

pub(crate) fn format_cetz_label(name: &str) -> String {
    let trimmed = name.trim();
    let mut chars = trimmed.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) if ch.is_ascii_alphabetic() => format!("[${}$]", ch),
        _ => format!("[#({:?})]", trimmed),
    }
}

pub(crate) fn cetz_label_position(point: &Point, label: &str) -> (f64, f64) {
    let x = export_units(point.x as f64);
    let y = export_units(-(point.y as f64));
    let radius = export_units(point.style.radius.max(1.0));
    let char_count = label.trim().chars().count().max(1) as f64;
    let half_width = char_count * 0.09;
    let half_height = 0.12;
    let gap = 0.16;
    let dx = radius + gap + half_width;
    let dy = radius + gap + half_height;
    match point.style.label_position {
        LabelPosition::North => (x, y + dy),
        LabelPosition::NorthEast => (x + dx, y + dy),
        LabelPosition::East => (x + dx, y),
        LabelPosition::SouthEast => (x + dx, y - dy),
        LabelPosition::South => (x, y - dy),
        LabelPosition::SouthWest => (x - dx, y - dy),
        LabelPosition::West => (x - dx, y),
        LabelPosition::NorthWest => (x - dx, y + dy),
    }
}

pub(crate) fn shape_description(shape: Shape, names: &BTreeMap<usize, String>) -> String {
    let point_name = |index: usize| {
        names
            .get(&index)
            .cloned()
            .unwrap_or_else(|| format!("P{}", index + 1))
    };
    match shape {
        Shape::Line { a, b } => format!("Line through {} and {}", point_name(a), point_name(b)),
        Shape::Segment { a, b } => format!("Segment {} - {}", point_name(a), point_name(b)),
        Shape::Parallel { point, reference } => format!(
            "Parallel through {} to shape {}",
            point_name(point),
            reference + 1
        ),
        Shape::Perpendicular { point, reference } => format!(
            "Perpendicular through {} to shape {}",
            point_name(point),
            reference + 1
        ),
        Shape::PerpendicularBisector { a, b } => {
            format!(
                "Perpendicular bisector of {} and {}",
                point_name(a),
                point_name(b)
            )
        }
        Shape::AngleBisector { a, vertex, b } => format!(
            "Angle bisector at {} between {} and {}",
            point_name(vertex),
            point_name(a),
            point_name(b)
        ),
        Shape::Circle { center, through } => format!(
            "Circle centered at {} through {}",
            point_name(center),
            point_name(through)
        ),
    }
}

pub(crate) fn export_object_bounds(
    points: &[Option<Point>],
    shapes: &[Option<ShapeObj>],
    width: f64,
    height: f64,
) -> Option<(f64, f64, f64, f64)> {
    let mut bounds: Option<(f64, f64, f64, f64)> = None;
    let extend = |bounds: &mut Option<(f64, f64, f64, f64)>,
                  min_x: f64,
                  min_y: f64,
                  max_x: f64,
                  max_y: f64| {
        *bounds = Some(match *bounds {
            Some((bx0, by0, bx1, by1)) => (
                bx0.min(min_x),
                by0.min(min_y),
                bx1.max(max_x),
                by1.max(max_y),
            ),
            None => (min_x, min_y, max_x, max_y),
        });
    };

    for point in points.iter().flatten() {
        let x = point.x as f64;
        let y = point.y as f64;
        let radius = point.style.radius.max(1.0);
        if point.style.show_point {
            extend(&mut bounds, x - radius, y - radius, x + radius, y + radius);
        }
        if point.style.show_label && !point.name.trim().is_empty() {
            let (label_x, label_y) =
                point_label_center(x, y, radius, point.style.label_position, &point.name);
            let half_width = (point.name.trim().chars().count() as f64 * 3.6).max(3.0);
            extend(
                &mut bounds,
                label_x - half_width,
                label_y - 6.0,
                label_x + half_width,
                label_y + 6.0,
            );
        }
    }

    for (index, maybe_shape) in shapes.iter().enumerate() {
        let Some(shape_obj) = maybe_shape else {
            continue;
        };
        if !shape_obj.style.show_shape {
            continue;
        }
        let Some(resolved) = resolve_shape(shapes, points, index) else {
            continue;
        };
        match resolved {
            ResolvedShape::Line { segment, .. } => {
                if let Some((p1, p2)) = segment {
                    extend(
                        &mut bounds,
                        p1.0.min(p2.0),
                        p1.1.min(p2.1),
                        p1.0.max(p2.0),
                        p1.1.max(p2.1),
                    );
                } else {
                    // Infinite lines are exported clipped to the whole canvas.
                    extend(&mut bounds, 0.0, 0.0, width, height);
                }
            }
            ResolvedShape::Circle { center, radius } => {
                extend(
                    &mut bounds,
                    center.0 - radius,
                    center.1 - radius,
                    center.0 + radius,
                    center.1 + radius,
                );
            }
        }
        if !shape_obj.name.trim().is_empty() {
            if let Some((label_x, label_y)) = resolved_shape_label_position(resolved, width, height)
            {
                let half_width = (shape_obj.name.trim().chars().count() as f64 * 3.6).max(3.0);
                extend(
                    &mut bounds,
                    label_x - half_width,
                    label_y - 6.0,
                    label_x + half_width,
                    label_y + 6.0,
                );
            }
        }
    }

    bounds
}

pub(crate) fn generate_cetz_code(
    points: &[Option<Point>],
    shapes: &[Option<ShapeObj>],
    width: f64,
    height: f64,
    include_grid: bool,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push("#import \"@preview/cetz:0.5.2\"".to_string());
    lines.push(String::new());
    lines.push("#figure(".to_string());
    lines.push("  cetz.canvas(length: 1.2cm, {".to_string());
    lines.push("    import cetz.draw: *".to_string());
    lines.push(String::new());

    let mut names: BTreeMap<usize, String> = BTreeMap::new();
    let mut used: BTreeSet<String> = BTreeSet::new();
    let mut point_lines: Vec<String> = Vec::new();
    for (index, maybe_point) in points.iter().enumerate() {
        let Some(point) = maybe_point else {
            continue;
        };
        let ident = sanitize_point_identifier(&point.name, &format!("P{}", index + 1), &mut used);
        names.insert(index, ident.clone());
        point_lines.push(format!(
            "    let {} = {}",
            ident,
            cetz_point_pair(point.x as f64, point.y as f64)
        ));
    }
    if !point_lines.is_empty() {
        lines.push("    // Point definitions".to_string());
        lines.extend(point_lines);
        lines.push(String::new());
    }

    if include_grid {
        if let Some((min_x, min_y, max_x, max_y)) =
            export_object_bounds(points, shapes, width, height)
        {
            let grid_min_x = ((min_x / GRID_SPACING).floor() * GRID_SPACING).clamp(0.0, width);
            let grid_max_x = ((max_x / GRID_SPACING).ceil() * GRID_SPACING).clamp(0.0, width);
            let grid_min_y = ((min_y / GRID_SPACING).floor() * GRID_SPACING).clamp(0.0, height);
            let grid_max_y = ((max_y / GRID_SPACING).ceil() * GRID_SPACING).clamp(0.0, height);

            if grid_min_x < grid_max_x && grid_min_y < grid_max_y {
                let grid_stroke = format!(
                    "(paint: {}, thickness: 0.8pt, dash: (4pt, 4pt))",
                    cetz_color("#64748b", 0.7)
                );
                let mut grid_lines = Vec::new();
                let first_x = (grid_min_x / GRID_SPACING).ceil() as i64;
                let last_x = (grid_max_x / GRID_SPACING).floor() as i64;
                for index in first_x..=last_x {
                    let x = index as f64 * GRID_SPACING;
                    grid_lines.push(format!(
                        "    line({}, {}, stroke: {})",
                        cetz_pair(export_units(x), -export_units(grid_min_y)),
                        cetz_pair(export_units(x), -export_units(grid_max_y)),
                        grid_stroke
                    ));
                }
                let first_y = (grid_min_y / GRID_SPACING).ceil() as i64;
                let last_y = (grid_max_y / GRID_SPACING).floor() as i64;
                for index in first_y..=last_y {
                    let y = index as f64 * GRID_SPACING;
                    grid_lines.push(format!(
                        "    line({}, {}, stroke: {})",
                        cetz_pair(export_units(grid_min_x), -export_units(y)),
                        cetz_pair(export_units(grid_max_x), -export_units(y)),
                        grid_stroke
                    ));
                }
                if !grid_lines.is_empty() {
                    lines.push("    // Grid".to_string());
                    lines.extend(grid_lines);
                    lines.push(String::new());
                }
            }
        }
    }

    let mut shape_lines: Vec<String> = Vec::new();
    for index in 0..shapes.len() {
        let Some(shape_obj) = shapes[index].as_ref() else {
            continue;
        };
        if !shape_obj.style.show_shape {
            continue;
        }
        let Some(resolved) = resolve_shape(shapes, points, index) else {
            continue;
        };
        let style = &shape_obj.style;
        let stroke = cetz_stroke(style);
        let comment = shape_description(shape_obj.shape, &names);
        match shape_obj.shape {
            Shape::Segment { a, b } if names.contains_key(&a) && names.contains_key(&b) => {
                shape_lines.push(format!("    // {comment}"));
                shape_lines.push(format!(
                    "    line({}, {}, stroke: {})",
                    names[&a], names[&b], stroke
                ));
            }
            Shape::Circle { center, through } => {
                if let ResolvedShape::Circle {
                    center: resolved_center,
                    radius,
                } = resolved
                {
                    let center_ref = names
                        .get(&center)
                        .cloned()
                        .unwrap_or_else(|| cetz_point_pair(resolved_center.0, resolved_center.1));
                    let through_name = names.get(&through).map(String::as_str).unwrap_or("?");
                    let fill = match &style.fill {
                        Some(color) => cetz_color(color, style.fill_opacity),
                        None => "none".to_string(),
                    };
                    shape_lines.push(format!("    // {comment} (through {through_name})"));
                    shape_lines.push(format!(
                        "    circle({center_ref}, radius: {}, stroke: {stroke}, fill: {fill})",
                        format_number(export_units(radius))
                    ));
                }
            }
            _ => {
                if let ResolvedShape::Line {
                    origin,
                    direction,
                    segment,
                } = resolved
                {
                    let clipped = match segment {
                        Some((p1, p2)) => Some((p1, p2)),
                        None => clip_line_to_rect(
                            origin.0,
                            origin.1,
                            origin.0 + direction.0,
                            origin.1 + direction.1,
                            width,
                            height,
                        ),
                    };
                    if let Some(((x1, y1), (x2, y2))) = clipped {
                        shape_lines.push(format!("    // {comment}"));
                        shape_lines.push(format!(
                            "    line({}, {}, stroke: {})",
                            cetz_point_pair(x1, y1),
                            cetz_point_pair(x2, y2),
                            stroke
                        ));
                    }
                }
            }
        }
        if !shape_obj.name.trim().is_empty() {
            if let Some((label_x, label_y)) = resolved_shape_label_position(resolved, width, height)
            {
                shape_lines.push(format!(
                    "    content({}, {})",
                    cetz_pair(export_units(label_x), export_units(-label_y)),
                    format_cetz_label(&shape_obj.name)
                ));
            }
        }
    }
    if !shape_lines.is_empty() {
        lines.push("    // Shapes".to_string());
        lines.extend(shape_lines);
        lines.push(String::new());
    }

    let mut marker_groups: Vec<((String, String), Vec<String>)> = Vec::new();
    for (index, maybe_point) in points.iter().enumerate() {
        let Some(point) = maybe_point else {
            continue;
        };
        if !point.style.show_point {
            continue;
        }
        let Some(ident) = names.get(&index) else {
            continue;
        };
        let radius = format_number(export_units(point.style.radius.max(1.0)));
        let fill = cetz_color(&point.style.color, 1.0);
        let key = (radius, fill);
        if let Some((_, identities)) = marker_groups
            .iter_mut()
            .find(|(existing_key, _)| *existing_key == key)
        {
            identities.push(ident.clone());
        } else {
            marker_groups.push((key, vec![ident.clone()]));
        }
    }

    let mut marker_lines: Vec<String> = Vec::new();
    for ((radius, fill), identities) in marker_groups {
        if identities.len() == 1 {
            marker_lines.push(format!(
                "    circle({}, radius: {}, fill: {}, stroke: none)",
                identities[0], radius, fill
            ));
        } else {
            marker_lines.push(format!("    for pos in ({}) {{", identities.join(", ")));
            marker_lines.push(format!(
                "      circle(pos, radius: {}, fill: {}, stroke: none)",
                radius, fill
            ));
            marker_lines.push("    }".to_string());
        }
    }
    if !marker_lines.is_empty() {
        lines.push("    // Point markers".to_string());
        lines.extend(marker_lines);
        lines.push(String::new());
    }

    let mut label_lines: Vec<String> = Vec::new();
    for (index, maybe_point) in points.iter().enumerate() {
        let Some(point) = maybe_point else {
            continue;
        };
        if names.get(&index).is_none() || !point.style.show_label || point.name.trim().is_empty() {
            continue;
        }
        let (label_x, label_y) = cetz_label_position(point, &point.name);
        label_lines.push(format!(
            "    content({}, {})",
            cetz_pair(label_x, label_y),
            format_cetz_label(&point.name)
        ));
    }
    if !label_lines.is_empty() {
        lines.push("    // Labels".to_string());
        lines.extend(label_lines);
    }

    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines.push("  }),".to_string());
    lines.push(")".to_string());
    lines.join("\n") + "\n"
}
