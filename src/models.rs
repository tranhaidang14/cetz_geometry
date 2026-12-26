#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelPosition {
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
    NorthWest,
}

impl LabelPosition {
    pub fn key(self) -> &'static str {
        match self {
            Self::North => "north",
            Self::NorthEast => "north-east",
            Self::East => "east",
            Self::SouthEast => "south-east",
            Self::South => "south",
            Self::SouthWest => "south-west",
            Self::West => "west",
            Self::NorthWest => "north-west",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "north" => Some(Self::North),
            "north-east" => Some(Self::NorthEast),
            "east" => Some(Self::East),
            "south-east" => Some(Self::SouthEast),
            "south" => Some(Self::South),
            "south-west" => Some(Self::SouthWest),
            "west" => Some(Self::West),
            "north-west" => Some(Self::NorthWest),
            _ => None,
        }
    }

    /// CeTZ/Typst anchor used to place the label on the chosen side of the point.
    pub fn cetz_anchor(self) -> &'static str {
        match self {
            Self::North => "south",
            Self::NorthEast => "south-west",
            Self::East => "west",
            Self::SouthEast => "north-west",
            Self::South => "north",
            Self::SouthWest => "north-east",
            Self::West => "east",
            Self::NorthWest => "south-east",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PointStyle {
    pub color: String,
    pub radius: f64,
    pub label_position: LabelPosition,
    pub show_point: bool,
    pub show_label: bool,
}

impl Default for PointStyle {
    fn default() -> Self {
        Self {
            color: "#000000".to_string(),
            radius: 4.0,
            label_position: LabelPosition::NorthEast,
            show_point: true,
            show_label: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    pub name: String,
    pub style: PointStyle,
}

impl Into<(f32, f32)> for Point {
    fn into(self) -> (f32, f32) {
        (self.x, self.y)
    }
}

impl Point {
    pub fn new(x: f32, y: f32, name: impl Into<String>) -> Self {
        Self {
            x,
            y,
            name: name.into(),
            style: PointStyle::default(),
        }
    }

    pub fn _move(&mut self, x: f32, y: f32) {
        self.x += x;
        self.y += y;
    }

    pub fn move_to(&mut self, x: f32, y: f32) {
        self.x = x;
        self.y = y;
    }
}

impl From<(f32, f32)> for Point {
    fn from((x, y): (f32, f32)) -> Self {
        Self::new(x, y, "")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// An infinite line clipped to the canvas.
    Line,
    /// A line segment between two points.
    Segment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    AddPoint,
    Select,
    DrawLine(LineKind),
    ParallelLine,
    PerpendicularLine,
    PerpendicularBisector,
    AngleBisector,
    Circle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineCap {
    Butt,
    Round,
    Square,
}

impl LineCap {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Butt => "butt",
            Self::Round => "round",
            Self::Square => "square",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineJoin {
    Miter,
    Round,
    Bevel,
}

impl LineJoin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Miter => "miter",
            Self::Round => "round",
            Self::Bevel => "bevel",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DashStyle {
    Solid,
    Dashed,
    Dotted,
    DashDotted,
    Custom(Vec<f64>),
}

impl DashStyle {
    pub fn key(&self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Dashed => "dashed",
            Self::Dotted => "dotted",
            Self::DashDotted => "dash-dotted",
            Self::Custom(_) => "custom",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapeStyle {
    pub stroke: String,
    pub thickness: f64,
    pub dash: DashStyle,
    pub opacity: f64,
    pub cap: LineCap,
    pub join: LineJoin,
    pub fill: Option<String>,
    pub fill_opacity: f64,
    pub show_shape: bool,
}

impl Default for ShapeStyle {
    fn default() -> Self {
        Self {
            stroke: "#000000".to_string(),
            thickness: 2.0,
            dash: DashStyle::Solid,
            opacity: 1.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            fill: None,
            fill_opacity: 0.25,
            show_shape: true,
        }
    }
}

/// A geometric object on the canvas. Constructions reference points and
/// earlier shapes so they update automatically when points are moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Line { a: usize, b: usize },
    Segment { a: usize, b: usize },
    Parallel { point: usize, reference: usize },
    Perpendicular { point: usize, reference: usize },
    PerpendicularBisector { a: usize, b: usize },
    AngleBisector { a: usize, vertex: usize, b: usize },
    Circle { center: usize, through: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapeObj {
    pub shape: Shape,
    pub style: ShapeStyle,
    pub name: String,
}

impl ShapeObj {
    pub fn new(shape: Shape) -> Self {
        Self {
            shape,
            style: ShapeStyle::default(),
            name: String::new(),
        }
    }
}
