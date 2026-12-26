//! Editor state types and stateful operations on Yew state handles.

use std::collections::BTreeSet;

use yew::prelude::*;

use crate::constants::{POINT_MERGE_RADIUS, SNAP_RADIUS};
use crate::geometry::{find_point, shape_intersection_target};
use crate::models::{Point, Shape, ShapeObj};

/// Selected point and shape indices on the canvas.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct Selection {
    pub(crate) points: BTreeSet<usize>,
    pub(crate) shapes: BTreeSet<usize>,
}

impl Selection {
    pub(crate) fn is_empty(&self) -> bool {
        self.points.is_empty() && self.shapes.is_empty()
    }
}

/// Partial input for the currently active construction tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct Pending {
    pub(crate) points: [Option<usize>; 3],
    pub(crate) shape: Option<usize>,
}

/// Active rectangular sweep-selection drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SweepState {
    pub(crate) start: (f32, f32),
    pub(crate) current: (f32, f32),
    pub(crate) additive: bool,
}

/// Active scaling drag from the selection bounding-box corner.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScaleDragState {
    pub(crate) center: (f32, f32),
    pub(crate) start_distance: f32,
    pub(crate) original_points: Vec<(usize, f32, f32)>,
}

/// Screen-space bounding box for the current selection and its scale handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SelectionBox {
    pub(crate) min_x: f32,
    pub(crate) min_y: f32,
    pub(crate) max_x: f32,
    pub(crate) max_y: f32,
    pub(crate) center: (f32, f32),
    pub(crate) handle: (f32, f32),
}

/// Undo snapshot of the complete drawing.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Snapshot {
    pub(crate) points: Vec<Option<Point>>,
    pub(crate) shapes: Vec<Option<ShapeObj>>,
}

pub(crate) fn add_point(points: &UseStateHandle<Vec<Option<Point>>>, x: f32, y: f32) -> usize {
    let mut next_points = (**points).clone();
    let index = next_points.len();
    next_points.push(Some(Point::new(x, y, "")));
    points.set(next_points);
    index
}

pub(crate) fn push_shape(shapes: &UseStateHandle<Vec<Option<ShapeObj>>>, shape: Shape) {
    let mut next_shapes = (**shapes).clone();
    next_shapes.push(Some(ShapeObj::new(shape)));
    shapes.set(next_shapes);
}

pub(crate) fn push_undo_snapshot(
    undo_stack: &UseStateHandle<Vec<Snapshot>>,
    points: &UseStateHandle<Vec<Option<Point>>>,
    shapes: &UseStateHandle<Vec<Option<ShapeObj>>>,
) {
    let mut stack = (**undo_stack).clone();
    stack.push(Snapshot {
        points: (**points).clone(),
        shapes: (**shapes).clone(),
    });
    if stack.len() > 100 {
        stack.remove(0);
    }
    undo_stack.set(stack);
}

pub(crate) fn undo_last(
    undo_stack: &UseStateHandle<Vec<Snapshot>>,
    points: &UseStateHandle<Vec<Option<Point>>>,
    shapes: &UseStateHandle<Vec<Option<ShapeObj>>>,
    selection: &UseStateHandle<Selection>,
    pending: &UseStateHandle<Pending>,
    selection_drag_last: &UseStateHandle<Option<(f32, f32)>>,
    scale_drag: &UseStateHandle<Option<ScaleDragState>>,
    sweep: &UseStateHandle<Option<SweepState>>,
    drag_undo_recorded: &UseStateHandle<bool>,
    cursor: &UseStateHandle<Option<(f32, f32)>>,
) {
    let mut stack = (**undo_stack).clone();
    let Some(snapshot) = stack.pop() else {
        return;
    };
    undo_stack.set(stack);
    points.set(snapshot.points);
    shapes.set(snapshot.shapes);
    selection.set(Selection::default());
    pending.set(Pending::default());
    selection_drag_last.set(None);
    scale_drag.set(None);
    sweep.set(None);
    drag_undo_recorded.set(false);
    cursor.set(None);
}

pub(crate) fn pick_or_create_point(
    points: &UseStateHandle<Vec<Option<Point>>>,
    shapes: &UseStateHandle<Vec<Option<ShapeObj>>>,
    x: f32,
    y: f32,
) -> usize {
    if let Some(index) = find_point(points, x, y, SNAP_RADIUS as f32) {
        return index;
    }
    let (snap_x, snap_y) =
        shape_intersection_target(shapes, points, x as f64, y as f64, SNAP_RADIUS)
            .map(|(ix, iy)| (ix as f32, iy as f32))
            .unwrap_or((x, y));
    add_point(points, snap_x, snap_y)
}

pub(crate) fn delete_selection(
    selection: &UseStateHandle<Selection>,
    points: &UseStateHandle<Vec<Option<Point>>>,
    shapes: &UseStateHandle<Vec<Option<ShapeObj>>>,
    undo_stack: &UseStateHandle<Vec<Snapshot>>,
) {
    let current = (**selection).clone();
    if current.is_empty() {
        return;
    }
    push_undo_snapshot(undo_stack, points, shapes);

    let mut next_points = (**points).clone();
    for index in current.points {
        if let Some(slot) = next_points.get_mut(index) {
            *slot = None;
        }
    }
    let mut next_shapes = (**shapes).clone();
    for index in current.shapes {
        if let Some(slot) = next_shapes.get_mut(index) {
            *slot = None;
        }
    }

    points.set(next_points);
    shapes.set(next_shapes);
    selection.set(Selection::default());
}

pub(crate) fn merge_overlaps(
    points: &UseStateHandle<Vec<Option<Point>>>,
    shapes: &UseStateHandle<Vec<Option<ShapeObj>>>,
    selection: &UseStateHandle<Selection>,
    pending: &UseStateHandle<Pending>,
) {
    let mut next_points = (**points).clone();
    let mut point_remap: Vec<Option<usize>> = (0..next_points.len()).map(Some).collect();

    // Merge points that lie within the overlap threshold.
    for i in 0..next_points.len() {
        let Some(pi) = next_points[i].clone() else {
            continue;
        };
        for j in (i + 1)..next_points.len() {
            let Some(pj) = next_points[j].clone() else {
                continue;
            };
            let dx = pi.x - pj.x;
            let dy = pi.y - pj.y;
            if dx * dx + dy * dy <= POINT_MERGE_RADIUS * POINT_MERGE_RADIUS {
                point_remap[j] = Some(i);
                next_points[j] = None;
            }
        }
    }

    // Rewrite point references and merge shapes with identical definitions.
    let mut next_shapes = (**shapes).clone();
    let mut shape_remap: Vec<Option<usize>> = vec![None; next_shapes.len()];
    let mut seen_shapes: Vec<(usize, Shape)> = Vec::new();

    for i in 0..next_shapes.len() {
        let Some(shape_obj) = next_shapes[i].clone() else {
            continue;
        };
        let mut shape_obj = shape_obj;
        shape_obj.shape = remap_shape_points(shape_obj.shape, &point_remap);
        shape_obj.shape = remap_shape_references(shape_obj.shape, &shape_remap);

        if let Some((keep_index, _)) = seen_shapes
            .iter()
            .find(|(_, existing)| shapes_equivalent(*existing, shape_obj.shape))
        {
            shape_remap[i] = Some(*keep_index);
            next_shapes[i] = None;
        } else {
            next_shapes[i] = Some(shape_obj.clone());
            shape_remap[i] = Some(i);
            seen_shapes.push((i, shape_obj.shape));
        }
    }

    if next_points == **points && next_shapes == **shapes {
        return;
    }

    points.set(next_points);
    shapes.set(next_shapes);

    let current_selection = (**selection).clone();
    let mut mapped_points = BTreeSet::new();
    for &index in &current_selection.points {
        if let Some(Some(mapped)) = point_remap.get(index) {
            mapped_points.insert(*mapped);
        }
    }
    let mut mapped_shapes = BTreeSet::new();
    for &index in &current_selection.shapes {
        if let Some(Some(mapped)) = shape_remap.get(index) {
            mapped_shapes.insert(*mapped);
        }
    }
    let next_selection = Selection {
        points: mapped_points,
        shapes: mapped_shapes,
    };
    if next_selection != current_selection {
        selection.set(next_selection);
    }

    let current_pending = **pending;
    let mut next_pending = current_pending;
    for index in &mut next_pending.points {
        if let Some(point_index) = *index {
            if let Some(Some(mapped)) = point_remap.get(point_index) {
                *index = Some(*mapped);
            }
        }
    }
    if let Some(shape_index) = next_pending.shape {
        if let Some(Some(mapped)) = shape_remap.get(shape_index) {
            next_pending.shape = Some(*mapped);
        }
    }
    if next_pending != current_pending {
        pending.set(next_pending);
    }
}

pub(crate) fn remap_point(index: usize, remap: &[Option<usize>]) -> usize {
    remap.get(index).and_then(|value| *value).unwrap_or(index)
}

pub(crate) fn remap_shape_points(shape: Shape, remap: &[Option<usize>]) -> Shape {
    match shape {
        Shape::Line { a, b } => Shape::Line {
            a: remap_point(a, remap),
            b: remap_point(b, remap),
        },
        Shape::Segment { a, b } => Shape::Segment {
            a: remap_point(a, remap),
            b: remap_point(b, remap),
        },
        Shape::Parallel { point, reference } => Shape::Parallel {
            point: remap_point(point, remap),
            reference,
        },
        Shape::Perpendicular { point, reference } => Shape::Perpendicular {
            point: remap_point(point, remap),
            reference,
        },
        Shape::PerpendicularBisector { a, b } => Shape::PerpendicularBisector {
            a: remap_point(a, remap),
            b: remap_point(b, remap),
        },
        Shape::AngleBisector { a, vertex, b } => Shape::AngleBisector {
            a: remap_point(a, remap),
            vertex: remap_point(vertex, remap),
            b: remap_point(b, remap),
        },
        Shape::Circle { center, through } => Shape::Circle {
            center: remap_point(center, remap),
            through: remap_point(through, remap),
        },
    }
}

pub(crate) fn remap_shape_references(shape: Shape, remap: &[Option<usize>]) -> Shape {
    let remap_reference = |reference: usize| {
        remap
            .get(reference)
            .and_then(|value| *value)
            .unwrap_or(reference)
    };
    match shape {
        Shape::Parallel { point, reference } => Shape::Parallel {
            point,
            reference: remap_reference(reference),
        },
        Shape::Perpendicular { point, reference } => Shape::Perpendicular {
            point,
            reference: remap_reference(reference),
        },
        other => other,
    }
}

pub(crate) fn unordered_pair(a: usize, b: usize) -> (usize, usize) {
    if a <= b { (a, b) } else { (b, a) }
}

pub(crate) fn shapes_equivalent(first: Shape, second: Shape) -> bool {
    match (first, second) {
        (Shape::Line { a: a1, b: b1 }, Shape::Line { a: a2, b: b2 })
        | (Shape::Segment { a: a1, b: b1 }, Shape::Segment { a: a2, b: b2 })
        | (
            Shape::PerpendicularBisector { a: a1, b: b1 },
            Shape::PerpendicularBisector { a: a2, b: b2 },
        ) => unordered_pair(a1, b1) == unordered_pair(a2, b2),
        (
            Shape::Parallel {
                point: p1,
                reference: r1,
            },
            Shape::Parallel {
                point: p2,
                reference: r2,
            },
        )
        | (
            Shape::Perpendicular {
                point: p1,
                reference: r1,
            },
            Shape::Perpendicular {
                point: p2,
                reference: r2,
            },
        ) => p1 == p2 && r1 == r2,
        (
            Shape::AngleBisector {
                a: a1,
                vertex: v1,
                b: b1,
            },
            Shape::AngleBisector {
                a: a2,
                vertex: v2,
                b: b2,
            },
        ) => v1 == v2 && unordered_pair(a1, b1) == unordered_pair(a2, b2),
        (
            Shape::Circle {
                center: c1,
                through: t1,
            },
            Shape::Circle {
                center: c2,
                through: t2,
            },
        ) => c1 == c2 && t1 == t2,
        _ => false,
    }
}
