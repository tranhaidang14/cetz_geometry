use std::collections::{HashMap, HashSet};

use crate::models::{
    DashStyle, LabelPosition, LineCap, LineJoin, Point, Shape, ShapeObj, ShapeStyle,
};

const PX_PER_UNIT: f64 = 100.0;

#[derive(Clone, Debug)]
pub struct ImportedDrawing {
    pub points: Vec<Option<Point>>,
    pub shapes: Vec<Option<ShapeObj>>,
}

impl ImportedDrawing {
    /// Reposition and, when needed, scale down an imported drawing so it fits
    /// in the visible canvas area.
    pub fn ensure_visible(&mut self, width: f64, height: f64) {
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let Some((min_x, min_y, max_x, max_y)) = self.geometry_bounds() else {
            return;
        };

        let safe_left = if width > 900.0 { 272.0 } else { 24.0 };
        let safe_right = if width > 900.0 {
            width - 360.0
        } else {
            width - 24.0
        };
        let safe_top = 24.0_f64;
        let safe_bottom = (height - 24.0).max(safe_top + 1.0);
        let padding = 20.0_f64;
        let fit_left = safe_left + padding;
        let fit_right = (safe_right - padding).max(fit_left + 1.0);
        let fit_top = safe_top + padding;
        let fit_bottom = (safe_bottom - padding).max(fit_top + 1.0);

        if min_x >= fit_left && max_x <= fit_right && min_y >= fit_top && max_y <= fit_bottom {
            return;
        }

        let bounds_width = (max_x - min_x).max(1e-6);
        let bounds_height = (max_y - min_y).max(1e-6);
        let available_width = (fit_right - fit_left).max(1.0);
        let available_height = (fit_bottom - fit_top).max(1.0);
        let mut scale = 1.0_f64;
        if bounds_width > available_width {
            scale = scale.min(available_width / bounds_width);
        }
        if bounds_height > available_height {
            scale = scale.min(available_height / bounds_height);
        }
        let scale = scale.clamp(0.02, 1.0);

        let target_x = (fit_left + fit_right) / 2.0;
        let target_y = (fit_top + fit_bottom) / 2.0;
        let current_x = (min_x + max_x) / 2.0;
        let current_y = (min_y + max_y) / 2.0;
        for point in self.points.iter_mut().flatten() {
            point.x = (target_x + (point.x as f64 - current_x) * scale) as f32;
            point.y = (target_y + (point.y as f64 - current_y) * scale) as f32;
        }
    }

    fn geometry_bounds(&self) -> Option<(f64, f64, f64, f64)> {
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

        for point in self.points.iter().flatten() {
            let x = point.x as f64;
            let y = point.y as f64;
            let radius = point.style.radius as f64;
            extend(&mut bounds, x - radius, y - radius, x + radius, y + radius);
        }
        for shape_obj in self.shapes.iter().flatten() {
            if let Shape::Circle { center, through } = shape_obj.shape {
                let (Some(Some(center)), Some(Some(through))) =
                    (self.points.get(center), self.points.get(through))
                else {
                    continue;
                };
                let cx = center.x as f64;
                let cy = center.y as f64;
                let dx = through.x as f64 - cx;
                let dy = through.y as f64 - cy;
                let radius = (dx * dx + dy * dy).sqrt();
                extend(
                    &mut bounds,
                    cx - radius,
                    cy - radius,
                    cx + radius,
                    cy + radius,
                );
            }
        }
        bounds
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Ident(String),
    Text(String),
    Content(String),
    Hex(String),
    Section(Section),
    Punct(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    PointDefinitions,
    Shapes,
    PointMarkers,
    Labels,
}

#[derive(Clone, Debug)]
enum Binding {
    Point(usize),
    Coord((f64, f64)),
    Scalar(f64),
}

struct CallArgs<'a> {
    positional: Vec<&'a [Token]>,
    named: Vec<(String, &'a [Token])>,
}

impl<'a> CallArgs<'a> {
    fn get(&self, key: &str) -> Option<&'a [Token]> {
        self.named
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| *value)
    }
}

struct Importer {
    points: Vec<Option<Point>>,
    shapes: Vec<Option<ShapeObj>>,
    section: Option<Section>,
    last_shape: Option<usize>,
    marked_points: HashSet<usize>,
    saw_point_definitions: bool,
    saw_point_markers_section: bool,
}

pub fn import_cetz(source: &str) -> Result<ImportedDrawing, String> {
    let cleaned = strip_grid_section(source);
    let tokens = tokenize(&cleaned);
    if tokens.is_empty() {
        return Err("No CeTZ code found.".to_string());
    }

    let mut importer = Importer {
        points: Vec::new(),
        shapes: Vec::new(),
        section: None,
        last_shape: None,
        marked_points: HashSet::new(),
        saw_point_definitions: false,
        saw_point_markers_section: false,
    };
    let mut env: HashMap<String, Binding> = HashMap::new();
    importer.process_tokens(&tokens, &mut env);

    if importer.saw_point_definitions || importer.saw_point_markers_section {
        for (index, slot) in importer.points.iter_mut().enumerate() {
            if let Some(point) = slot {
                point.style.show_point = importer.marked_points.contains(&index);
            }
        }
    }

    if importer.points.iter().all(Option::is_none) && importer.shapes.iter().all(Option::is_none) {
        return Err(
            "No drawable CeTZ objects were found. Supported: point definitions, line(), circle(), and content() labels."
                .to_string(),
        );
    }

    Ok(ImportedDrawing {
        points: importer.points,
        shapes: importer.shapes,
    })
}

fn strip_grid_section(source: &str) -> String {
    let mut output = String::new();
    let mut skipping_grid = false;
    let mut skipped_any = false;
    for line in source.lines() {
        let trimmed = line.trim();
        if skipping_grid {
            if trimmed.is_empty() {
                skipping_grid = false;
                output.push('\n');
            } else {
                skipped_any = true;
            }
            continue;
        }
        if trimmed == "// Grid" {
            skipping_grid = true;
            continue;
        }
        output.push_str(line);
        output.push('\n');
    }
    if skipped_any || !output.is_empty() {
        output
    } else {
        source.to_string()
    }
}

fn tokenize(source: &str) -> Vec<Token> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch == '/' && chars.get(i + 1) == Some(&'/') {
            i += 2;
            let start = i;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            let comment: String = chars[start..i].iter().collect();
            let comment = comment.trim();
            if comment.starts_with("Point definitions") {
                tokens.push(Token::Section(Section::PointDefinitions));
            } else if comment.starts_with("Shapes") {
                tokens.push(Token::Section(Section::Shapes));
            } else if comment.starts_with("Point markers") {
                tokens.push(Token::Section(Section::PointMarkers));
            } else if comment.starts_with("Labels") {
                tokens.push(Token::Section(Section::Labels));
            }
            continue;
        }
        if ch == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        if ch == '"' {
            let (text, next) = lex_string(&chars, i + 1);
            tokens.push(Token::Text(text));
            i = next;
            continue;
        }
        if ch == '[' {
            let (content, next) = lex_content(&chars, i + 1);
            tokens.push(Token::Content(content));
            i = next;
            continue;
        }
        if ch == '#' {
            if let Some((hex, next)) = lex_hex_color(&chars, i + 1) {
                tokens.push(Token::Hex(hex));
                i = next;
                continue;
            }
            tokens.push(Token::Punct('#'));
            i += 1;
            continue;
        }
        if ch.is_ascii_digit()
            || (ch == '.' && chars.get(i + 1).is_some_and(|c| c.is_ascii_digit()))
        {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i < chars.len() && chars[i] == '.' {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let save = i;
                i += 1;
                if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                    i += 1;
                }
                let digit_start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i == digit_start {
                    i = save;
                }
            }
            let text: String = chars[start..i].iter().collect();
            if let Ok(value) = text.parse::<f64>() {
                tokens.push(Token::Number(value));
            } else {
                tokens.push(Token::Number(0.0));
            }
            continue;
        }
        if ch.is_alphabetic() || ch == '_' {
            let start = i;
            i += 1;
            while i < chars.len() {
                let next = chars[i];
                if next.is_alphanumeric() || next == '_' {
                    i += 1;
                } else if next == '-' {
                    i += 1;
                } else {
                    break;
                }
            }
            let ident: String = chars[start..i].iter().collect();
            tokens.push(Token::Ident(ident));
            continue;
        }
        tokens.push(Token::Punct(ch));
        i += 1;
    }

    tokens
}

fn lex_string(chars: &[char], start: usize) -> (String, usize) {
    let mut out = String::new();
    let mut i = start;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            return (out, i + 1);
        }
        if ch == '\\' && i + 1 < chars.len() {
            let escaped = chars[i + 1];
            match escaped {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                'u' if chars.get(i + 2) == Some(&'{') => {
                    let mut end = i + 3;
                    let mut code = String::new();
                    while end < chars.len() && chars[end] != '}' {
                        code.push(chars[end]);
                        end += 1;
                    }
                    if let Ok(value) = u32::from_str_radix(&code, 16) {
                        if let Some(decoded) = char::from_u32(value) {
                            out.push(decoded);
                        }
                    }
                    i = (end + 1).min(chars.len());
                    continue;
                }
                other => out.push(other),
            }
            i += 2;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    (out, i)
}

fn lex_content(chars: &[char], start: usize) -> (String, usize) {
    let mut out = String::new();
    let mut depth = 1_i32;
    let mut i = start;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '[' {
            depth += 1;
            out.push(ch);
            i += 1;
        } else if ch == ']' {
            depth -= 1;
            if depth == 0 {
                return (out, i + 1);
            }
            out.push(ch);
            i += 1;
        } else if ch == '"' {
            out.push(ch);
            i += 1;
            while i < chars.len() {
                let inner = chars[i];
                out.push(inner);
                i += 1;
                if inner == '\\' && i < chars.len() {
                    out.push(chars[i]);
                    i += 1;
                } else if inner == '"' {
                    break;
                }
            }
        } else {
            out.push(ch);
            i += 1;
        }
    }
    (out, i)
}

fn lex_hex_color(chars: &[char], start: usize) -> Option<(String, usize)> {
    for len in [8_usize, 6, 4, 3] {
        if start + len > chars.len() {
            continue;
        }
        let candidate = &chars[start..start + len];
        if !candidate.iter().all(|ch| ch.is_ascii_hexdigit()) {
            continue;
        }
        let next_is_word = chars
            .get(start + len)
            .is_some_and(|ch| ch.is_alphanumeric() || *ch == '_');
        if next_is_word {
            continue;
        }
        let text: String = candidate.iter().collect();
        return Some((format!("#{}", text.to_ascii_lowercase()), start + len));
    }
    None
}

fn next_is(tokens: &[Token], index: usize, expected: char) -> bool {
    matches!(tokens.get(index), Some(Token::Punct(ch)) if *ch == expected)
}

fn find_matching(tokens: &[Token], open_index: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0_i32;
    for (index, token) in tokens.iter().enumerate().skip(open_index) {
        if let Token::Punct(ch) = token {
            if *ch == open {
                depth += 1;
            } else if *ch == close {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
        }
    }
    None
}

fn split_top_level<'a>(tokens: &'a [Token], delimiter: char) -> Vec<&'a [Token]> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0_i32;
    for (index, token) in tokens.iter().enumerate() {
        if let Token::Punct(ch) = token {
            match *ch {
                '(' | '{' | '[' => depth += 1,
                ')' | '}' | ']' => depth -= 1,
                c if c == delimiter && depth == 0 => {
                    parts.push(&tokens[start..index]);
                    start = index + 1;
                }
                _ => {}
            }
        }
    }
    parts.push(&tokens[start..]);
    parts
}

fn find_top_level(tokens: &[Token], target: char) -> Option<usize> {
    let mut depth = 0_i32;
    for (index, token) in tokens.iter().enumerate() {
        if let Token::Punct(ch) = token {
            if *ch == target && depth == 0 {
                return Some(index);
            }
            match *ch {
                '(' | '{' | '[' => depth += 1,
                ')' | '}' | ']' => depth -= 1,
                _ => {}
            }
        }
    }
    None
}

fn split_args(tokens: &[Token]) -> CallArgs<'_> {
    let mut positional = Vec::new();
    let mut named = Vec::new();
    for part in split_top_level(tokens, ',') {
        if part.is_empty() {
            continue;
        }
        if let Some(colon_index) = find_top_level(part, ':') {
            let key_part = &part[..colon_index];
            if let Some(Token::Ident(name)) = key_part
                .iter()
                .find(|token| matches!(token, Token::Ident(_)))
            {
                named.push((name.clone(), &part[colon_index + 1..]));
                continue;
            }
        }
        positional.push(part);
    }
    CallArgs { positional, named }
}

impl Importer {
    fn process_tokens(&mut self, tokens: &[Token], env: &mut HashMap<String, Binding>) {
        let mut index = 0;
        while index < tokens.len() {
            match &tokens[index] {
                Token::Section(section) => {
                    self.section = Some(*section);
                    if *section == Section::PointDefinitions {
                        self.saw_point_definitions = true;
                    } else if *section == Section::PointMarkers {
                        self.saw_point_markers_section = true;
                    }
                    index += 1;
                }
                Token::Punct('#') => {
                    index += 1;
                }
                Token::Ident(word) if word == "let" => {
                    if let (Some(Token::Ident(name)), Some(Token::Punct('='))) =
                        (tokens.get(index + 1), tokens.get(index + 2))
                    {
                        if let Some((value, next)) = self.parse_value_at(tokens, index + 3, env) {
                            let binding = match value {
                                Binding::Coord((x, y)) => Binding::Point(
                                    self.create_point(x * PX_PER_UNIT, -y * PX_PER_UNIT),
                                ),
                                other => other,
                            };
                            env.insert(name.clone(), binding);
                            index = next;
                            continue;
                        }
                    }
                    index += 1;
                }
                Token::Ident(word) if word == "for" => {
                    if let Some(next) = self.handle_for(tokens, index, env) {
                        index = next;
                    } else {
                        index += 1;
                    }
                }
                Token::Ident(word) if word == "line" && next_is(tokens, index + 1, '(') => {
                    if let Some(close) = find_matching(tokens, index + 1, '(', ')') {
                        let args = split_args(&tokens[index + 2..close]);
                        self.handle_line(&args, env);
                        index = close + 1;
                    } else {
                        index += 1;
                    }
                }
                Token::Ident(word) if word == "circle" && next_is(tokens, index + 1, '(') => {
                    if let Some(close) = find_matching(tokens, index + 1, '(', ')') {
                        let args = split_args(&tokens[index + 2..close]);
                        self.handle_circle(&args, env);
                        index = close + 1;
                    } else {
                        index += 1;
                    }
                }
                Token::Ident(word) if word == "content" && next_is(tokens, index + 1, '(') => {
                    if let Some(close) = find_matching(tokens, index + 1, '(', ')') {
                        let args = split_args(&tokens[index + 2..close]);
                        self.handle_content(&args, env);
                        index = close + 1;
                    } else {
                        index += 1;
                    }
                }
                _ => {
                    index += 1;
                }
            }
        }
    }

    fn handle_for(
        &mut self,
        tokens: &[Token],
        index: usize,
        env: &mut HashMap<String, Binding>,
    ) -> Option<usize> {
        let variable = match tokens.get(index + 1) {
            Some(Token::Ident(name)) => name.clone(),
            _ => return None,
        };
        let is_in = matches!(tokens.get(index + 2), Some(Token::Ident(word)) if word == "in");
        if !is_in {
            return None;
        }

        let mut brace_index = None;
        let mut depth = 0_i32;
        let mut cursor = index + 3;
        while cursor < tokens.len() {
            if let Token::Punct(ch) = &tokens[cursor] {
                match *ch {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    '{' if depth == 0 => {
                        brace_index = Some(cursor);
                        break;
                    }
                    _ => {}
                }
            }
            cursor += 1;
        }
        let brace_index = brace_index?;
        let close_brace = find_matching(tokens, brace_index, '{', '}')?;
        let iterable = &tokens[index + 3..brace_index];
        let body = &tokens[brace_index + 1..close_brace];

        let items = self.eval_iterable(iterable, env);
        if items.is_empty() {
            return Some(close_brace + 1);
        }

        let previous = env.get(&variable).cloned();
        for item in items {
            env.insert(variable.clone(), item);
            self.process_tokens(body, env);
        }
        match previous {
            Some(value) => {
                env.insert(variable, value);
            }
            None => {
                env.remove(&variable);
            }
        }
        Some(close_brace + 1)
    }

    fn eval_iterable(&self, tokens: &[Token], env: &HashMap<String, Binding>) -> Vec<Binding> {
        let trimmed = trim_parens(tokens);
        let mut items = Vec::new();
        for part in split_top_level(trimmed, ',') {
            let part = part
                .iter()
                .position(|token| !matches!(token, Token::Punct(';')))
                .map(|start| &part[start..])
                .unwrap_or(part);
            if part.is_empty() {
                continue;
            }
            if let Some((value, _)) = self.parse_value_at(part, 0, env) {
                items.push(value);
            }
        }
        items
    }

    fn create_point(&mut self, x: f64, y: f64) -> usize {
        let mut point = Point::new(x as f32, y as f32, "");
        point.style.show_point = false;
        let index = self.points.len();
        self.points.push(Some(point));
        index
    }

    fn find_point_near(&self, x: f64, y: f64, tolerance: f64) -> Option<usize> {
        let mut best: Option<(usize, f64)> = None;
        for (index, slot) in self.points.iter().enumerate() {
            let Some(point) = slot else {
                continue;
            };
            let dx = point.x as f64 - x;
            let dy = point.y as f64 - y;
            let distance_sq = dx * dx + dy * dy;
            if distance_sq <= tolerance * tolerance
                && best.is_none_or(|(_, best_distance)| distance_sq < best_distance)
            {
                best = Some((index, distance_sq));
            }
        }
        best.map(|(index, _)| index)
    }

    fn resolve_anchor(
        &mut self,
        tokens: &[Token],
        env: &HashMap<String, Binding>,
        visible_on_create: bool,
    ) -> Option<usize> {
        let (value, _) = self.parse_value_at(tokens, 0, env)?;
        match value {
            Binding::Point(index) => Some(index),
            Binding::Coord((x, y)) => {
                let px = x * PX_PER_UNIT;
                let py = -y * PX_PER_UNIT;
                if let Some(index) = self.find_point_near(px, py, 1.5) {
                    if visible_on_create {
                        self.mark_point_visible(index);
                    }
                    return Some(index);
                }
                let index = self.create_point(px, py);
                if visible_on_create {
                    self.mark_point_visible(index);
                }
                Some(index)
            }
            Binding::Scalar(_) => None,
        }
    }

    fn mark_point_visible(&mut self, index: usize) {
        if let Some(Some(point)) = self.points.get_mut(index) {
            point.style.show_point = true;
        }
        self.marked_points.insert(index);
    }

    fn parse_value_at(
        &self,
        tokens: &[Token],
        start: usize,
        env: &HashMap<String, Binding>,
    ) -> Option<(Binding, usize)> {
        self.parse_add(tokens, start, env)
    }

    fn parse_add(
        &self,
        tokens: &[Token],
        start: usize,
        env: &HashMap<String, Binding>,
    ) -> Option<(Binding, usize)> {
        let (mut value, mut pos) = self.parse_mul(tokens, start, env)?;
        loop {
            let op = match tokens.get(pos) {
                Some(Token::Punct(ch @ ('+' | '-'))) => *ch,
                _ => break,
            };
            let (right, next) = self.parse_mul(tokens, pos + 1, env)?;
            let Some(lhs) = binding_scalar(&value) else {
                break;
            };
            let Some(rhs) = binding_scalar(&right) else {
                break;
            };
            value = Binding::Scalar(apply_binary(lhs, op, rhs)?);
            pos = next;
        }
        Some((value, pos))
    }

    fn parse_mul(
        &self,
        tokens: &[Token],
        start: usize,
        env: &HashMap<String, Binding>,
    ) -> Option<(Binding, usize)> {
        let (mut value, mut pos) = self.parse_unary(tokens, start, env)?;
        loop {
            let op = match tokens.get(pos) {
                Some(Token::Punct(ch @ ('*' | '/'))) => *ch,
                _ => break,
            };
            let (right, next) = self.parse_unary(tokens, pos + 1, env)?;
            let Some(lhs) = binding_scalar(&value) else {
                break;
            };
            let Some(rhs) = binding_scalar(&right) else {
                break;
            };
            value = Binding::Scalar(apply_binary(lhs, op, rhs)?);
            pos = next;
        }
        Some((value, pos))
    }

    fn parse_unary(
        &self,
        tokens: &[Token],
        start: usize,
        env: &HashMap<String, Binding>,
    ) -> Option<(Binding, usize)> {
        match tokens.get(start) {
            Some(Token::Punct('-')) => {
                let (value, pos) = self.parse_unary(tokens, start + 1, env)?;
                match value {
                    Binding::Scalar(number) => Some((Binding::Scalar(-number), pos)),
                    Binding::Coord((x, y)) => Some((Binding::Coord((-x, -y)), pos)),
                    Binding::Point(_) => None,
                }
            }
            Some(Token::Punct('+')) => self.parse_unary(tokens, start + 1, env),
            _ => self.parse_primary(tokens, start, env),
        }
    }

    fn parse_primary(
        &self,
        tokens: &[Token],
        start: usize,
        env: &HashMap<String, Binding>,
    ) -> Option<(Binding, usize)> {
        match tokens.get(start)? {
            Token::Number(number) => {
                let mut pos = start + 1;
                if let Some(Token::Ident(unit)) = tokens.get(pos) {
                    if is_unit(unit) {
                        pos += 1;
                    }
                } else if matches!(tokens.get(pos), Some(Token::Punct('%'))) {
                    pos += 1;
                }
                Some((Binding::Scalar(*number), pos))
            }
            Token::Ident(name) => {
                if name == "pi" {
                    return Some((Binding::Scalar(std::f64::consts::PI), start + 1));
                }
                let value = env.get(name)?.clone();
                Some((value, start + 1))
            }
            Token::Punct('(') => {
                let close = find_matching(tokens, start, '(', ')')?;
                let inner = &tokens[start + 1..close];
                let parts = split_top_level(inner, ',');
                let value = if parts.len() >= 2 {
                    let first = self.parse_scalar_slice(parts[0], env)?;
                    let second = self.parse_scalar_slice(parts[1], env)?;
                    Binding::Coord((first, second))
                } else {
                    self.parse_value_at(inner, 0, env)?.0
                };
                Some((value, close + 1))
            }
            _ => None,
        }
    }

    fn parse_scalar_slice(&self, tokens: &[Token], env: &HashMap<String, Binding>) -> Option<f64> {
        let (value, _) = self.parse_value_at(tokens, 0, env)?;
        binding_scalar(&value)
    }

    fn parse_scalar(&self, tokens: &[Token], env: &HashMap<String, Binding>) -> Option<f64> {
        let trimmed = if tokens
            .first()
            .is_some_and(|token| matches!(token, Token::Punct('(')))
            && tokens
                .last()
                .is_some_and(|token| matches!(token, Token::Punct(')')))
        {
            trim_parens(tokens)
        } else {
            tokens
        };
        self.parse_scalar_slice(trimmed, env)
    }

    fn parse_length(&self, tokens: &[Token], env: &HashMap<String, Binding>) -> Option<f64> {
        let unit = tokens.iter().rev().find_map(|token| match token {
            Token::Ident(name) if is_unit(name) && name != "%" => Some(name.as_str()),
            _ => None,
        });
        let value = self.parse_scalar(tokens, env)?;
        Some(match unit {
            Some("cm") => value * 28.346_456,
            Some("mm") => value * 2.834_645_6,
            Some("in") => value * 72.0,
            Some("em") => value * 11.0,
            _ => value,
        })
    }
}

fn binding_scalar(value: &Binding) -> Option<f64> {
    match value {
        Binding::Scalar(number) => Some(*number),
        _ => None,
    }
}

fn apply_binary(lhs: f64, op: char, rhs: f64) -> Option<f64> {
    let value = match op {
        '+' => lhs + rhs,
        '-' => lhs - rhs,
        '*' => lhs * rhs,
        '/' => {
            if rhs.abs() < 1e-12 {
                return None;
            }
            lhs / rhs
        }
        _ => return None,
    };
    value.is_finite().then_some(value)
}

fn is_unit(name: &str) -> bool {
    matches!(
        name,
        "pt" | "cm" | "mm" | "in" | "em" | "px" | "deg" | "rad" | "%"
    )
}

fn trim_parens(tokens: &[Token]) -> &[Token] {
    if tokens
        .first()
        .is_some_and(|token| matches!(token, Token::Punct('(')))
        && find_matching(tokens, 0, '(', ')') == Some(tokens.len() - 1)
    {
        &tokens[1..tokens.len() - 1]
    } else {
        tokens
    }
}

impl Importer {
    fn handle_line(&mut self, args: &CallArgs, env: &HashMap<String, Binding>) {
        if args.positional.len() < 2 {
            return;
        }
        let style = self.parse_shape_style(args, env);
        let mut point_indices = Vec::new();
        for anchor in &args.positional {
            if let Some(index) = self.resolve_anchor(anchor, env, false) {
                point_indices.push(index);
            } else {
                return;
            }
        }
        for pair in point_indices.windows(2) {
            let a = pair[0];
            let b = pair[1];
            if a == b {
                continue;
            }
            let shape = ShapeObj {
                shape: Shape::Segment { a, b },
                style: style.clone(),
                name: String::new(),
            };
            let index = self.shapes.len();
            self.shapes.push(Some(shape));
            self.last_shape = Some(index);
        }
    }

    fn is_marker_circle(&self, args: &CallArgs, env: &HashMap<String, Binding>) -> bool {
        match self.section {
            Some(Section::PointMarkers) => true,
            Some(Section::Shapes) => false,
            _ => {
                let stroke_none = args.get("stroke").is_some_and(|value| is_none_value(value));
                let has_fill = args.get("fill").is_some();
                let small_radius = args
                    .get("radius")
                    .and_then(|value| self.parse_scalar(value, env))
                    .is_some_and(|radius| radius.abs() <= 0.25);
                args.positional.len() == 1 && stroke_none && has_fill && small_radius
            }
        }
    }

    fn handle_circle(&mut self, args: &CallArgs, env: &HashMap<String, Binding>) {
        if args.positional.is_empty() {
            return;
        }
        if self.is_marker_circle(args, env) {
            let Some(anchor) = &args.positional.first() else {
                return;
            };
            let Some(point_index) = self.resolve_anchor(anchor, env, true) else {
                return;
            };
            let radius_px = args
                .get("radius")
                .and_then(|value| self.parse_scalar(value, env))
                .map(|radius| (radius * PX_PER_UNIT).clamp(1.0, 32.0))
                .unwrap_or(4.0);
            let color = args
                .get("fill")
                .and_then(|value| self.parse_color(value, env))
                .map(|(hex, _)| hex)
                .unwrap_or_else(|| "#000000".to_string());
            if let Some(Some(point)) = self.points.get_mut(point_index) {
                point.style.radius = radius_px;
                point.style.color = color;
                point.style.show_point = true;
            }
            self.mark_point_visible(point_index);
            return;
        }

        let Some(center) = self.resolve_anchor(args.positional[0], env, false) else {
            return;
        };
        let radius_px = args
            .get("radius")
            .and_then(|value| self.parse_scalar(value, env))
            .map(|radius| (radius * PX_PER_UNIT).abs());
        let through = if let Some(radius_px) = radius_px {
            if let Some(index) = self.find_point_on_circle(center, radius_px) {
                index
            } else if let Some(Some(center_point)) = self.points.get(center) {
                let x = center_point.x as f64 + radius_px;
                let y = center_point.y as f64;
                self.create_point(x, y)
            } else {
                return;
            }
        } else if let Some(second) = args.positional.get(1) {
            match self.resolve_anchor(second, env, false) {
                Some(index) if index != center => index,
                _ => return,
            }
        } else {
            return;
        };

        let style = self.parse_shape_style(args, env);
        let shape = ShapeObj {
            shape: Shape::Circle { center, through },
            style,
            name: String::new(),
        };
        let index = self.shapes.len();
        self.shapes.push(Some(shape));
        self.last_shape = Some(index);
    }

    fn find_point_on_circle(&self, center_index: usize, radius_px: f64) -> Option<usize> {
        let Some(Some(center)) = self.points.get(center_index) else {
            return None;
        };
        let cx = center.x as f64;
        let cy = center.y as f64;
        let tolerance = 2.0;
        let mut best: Option<(usize, f64)> = None;
        for (index, slot) in self.points.iter().enumerate() {
            if index == center_index {
                continue;
            }
            let Some(point) = slot else {
                continue;
            };
            let dx = point.x as f64 - cx;
            let dy = point.y as f64 - cy;
            let distance = (dx * dx + dy * dy).sqrt();
            let difference = (distance - radius_px).abs();
            if difference <= tolerance
                && best.is_none_or(|(_, best_difference)| difference < best_difference)
            {
                best = Some((index, difference));
            }
        }
        best.map(|(index, _)| index)
    }

    fn handle_content(&mut self, args: &CallArgs, env: &HashMap<String, Binding>) {
        if args.positional.len() < 2 {
            return;
        }
        let Some(label) = label_from_tokens(args.positional[1]) else {
            return;
        };
        if label.trim().is_empty() {
            return;
        }

        if self.section == Some(Section::Shapes) {
            if let Some(shape_index) = self.last_shape {
                if let Some(Some(shape)) = self.shapes.get_mut(shape_index) {
                    shape.name = label;
                    return;
                }
            }
        }

        let anchor_value = self
            .parse_value_at(args.positional[0], 0, env)
            .map(|(v, _)| v);
        match anchor_value {
            Some(Binding::Point(index)) => {
                self.assign_point_label(index, label, None);
            }
            Some(Binding::Coord((x, y))) => {
                let target = self.find_point_label_target((x, y), &label);
                if let Some((index, position)) = target {
                    self.assign_point_label(index, label, Some(position));
                } else if self.section != Some(Section::Labels) {
                    if let Some(shape_index) = self.last_shape {
                        if let Some(Some(shape)) = self.shapes.get_mut(shape_index) {
                            shape.name = label;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn assign_point_label(&mut self, index: usize, label: String, position: Option<LabelPosition>) {
        if let Some(Some(point)) = self.points.get_mut(index) {
            point.name = label;
            point.style.show_label = true;
            if let Some(position) = position {
                point.style.label_position = position;
            }
        }
    }

    fn find_point_label_target(
        &self,
        anchor_units: (f64, f64),
        label: &str,
    ) -> Option<(usize, LabelPosition)> {
        const POSITIONS: [LabelPosition; 8] = [
            LabelPosition::North,
            LabelPosition::NorthEast,
            LabelPosition::East,
            LabelPosition::SouthEast,
            LabelPosition::South,
            LabelPosition::SouthWest,
            LabelPosition::West,
            LabelPosition::NorthWest,
        ];
        let tolerance = 0.18_f64;
        let mut best: Option<(usize, LabelPosition, f64)> = None;
        for (index, slot) in self.points.iter().enumerate() {
            let Some(point) = slot else {
                continue;
            };
            for position in POSITIONS {
                let expected = expected_label_position(point, label, position);
                let dx = expected.0 - anchor_units.0;
                let dy = expected.1 - anchor_units.1;
                let distance_sq = dx * dx + dy * dy;
                if distance_sq <= tolerance * tolerance
                    && best.is_none_or(|(_, _, best_distance)| distance_sq < best_distance)
                {
                    best = Some((index, position, distance_sq));
                }
            }
        }
        best.map(|(index, position, _)| (index, position))
    }

    fn parse_shape_style(&self, args: &CallArgs, env: &HashMap<String, Binding>) -> ShapeStyle {
        let mut style = ShapeStyle::default();
        if let Some(stroke) = args.get("stroke") {
            self.apply_stroke_style(&mut style, stroke, env);
        }
        if let Some(fill) = args.get("fill") {
            if is_none_value(fill) {
                style.fill = None;
            } else if let Some((hex, opacity)) = self.parse_color(fill, env) {
                style.fill = Some(hex);
                style.fill_opacity = opacity.clamp(0.0, 1.0);
            }
        }
        style
    }

    fn apply_stroke_style(
        &self,
        style: &mut ShapeStyle,
        tokens: &[Token],
        env: &HashMap<String, Binding>,
    ) {
        if is_none_value(tokens) {
            style.stroke = "#000000".to_string();
            style.opacity = 0.0;
            return;
        }
        let inner = trim_parens(tokens);
        let args = split_args(inner);
        if !args.named.is_empty() {
            for (key, value) in &args.named {
                match key.as_str() {
                    "paint" => {
                        if let Some((hex, opacity)) = self.parse_color(value, env) {
                            style.stroke = hex;
                            style.opacity = opacity;
                        }
                    }
                    "thickness" => {
                        if let Some(thickness) = self.parse_length(value, env) {
                            style.thickness = thickness.clamp(0.1, 64.0);
                        }
                    }
                    "dash" => {
                        if let Some(dash) = self.parse_dash(value, env) {
                            style.dash = dash;
                        }
                    }
                    "cap" => {
                        if let Some(cap) = parse_cap(value) {
                            style.cap = cap;
                        }
                    }
                    "join" => {
                        if let Some(join) = parse_join(value) {
                            style.join = join;
                        }
                    }
                    _ => {}
                }
            }
            return;
        }

        if let Some(thickness) = self.parse_length(tokens, env) {
            style.thickness = thickness.clamp(0.1, 64.0);
        } else if let Some((hex, opacity)) = self.parse_color(tokens, env) {
            style.stroke = hex;
            style.opacity = opacity;
        }
    }

    fn parse_dash(&self, tokens: &[Token], env: &HashMap<String, Binding>) -> Option<DashStyle> {
        if is_none_value(tokens) {
            return Some(DashStyle::Solid);
        }
        let inner = trim_parens(tokens);
        let args = split_args(inner);
        if args.positional.len() == 1 {
            if let Some(name) = token_keyword(args.positional[0]) {
                return Some(match name.as_str() {
                    "solid" | "none" => DashStyle::Solid,
                    "dashed" => DashStyle::Dashed,
                    "dotted" => DashStyle::Dotted,
                    "dash-dotted" | "dashdotted" => DashStyle::DashDotted,
                    _ => DashStyle::Dashed,
                });
            }
        }
        let mut values = Vec::new();
        for part in &args.positional {
            if let Some(value) = self.parse_length(part, env) {
                if value > 0.0 {
                    values.push(value);
                }
            }
        }
        if values.is_empty() {
            Some(DashStyle::Solid)
        } else {
            Some(DashStyle::Custom(values))
        }
    }

    fn parse_color(
        &self,
        tokens: &[Token],
        env: &HashMap<String, Binding>,
    ) -> Option<(String, f64)> {
        let mut hex: Option<String> = None;
        let mut opacity = 1.0_f64;
        let mut index = 0;
        while index < tokens.len() {
            match &tokens[index] {
                Token::Hex(value) => {
                    if hex.is_none() {
                        hex = Some(normalize_hex(value));
                    }
                    index += 1;
                }
                Token::Text(value) => {
                    if hex.is_none() {
                        let trimmed = value.trim();
                        if trimmed.starts_with('#') {
                            hex = Some(normalize_hex(trimmed));
                        } else if let Some(color) = css_color(trimmed) {
                            hex = Some(color.to_string());
                        }
                    }
                    index += 1;
                }
                Token::Ident(name) => {
                    if let Some(color) = css_color(name) {
                        if hex.is_none() {
                            hex = Some(color.to_string());
                        }
                        index += 1;
                    } else if (name == "rgb" || name == "rgba") && next_is(tokens, index + 1, '(') {
                        if let Some(close) = find_matching(tokens, index + 1, '(', ')') {
                            let args = split_args(&tokens[index + 2..close]);
                            if let Some((value, extra_opacity)) = self.parse_rgb_args(&args, env) {
                                if hex.is_none() {
                                    hex = Some(value);
                                }
                                opacity = (opacity * extra_opacity).clamp(0.0, 1.0);
                            }
                            index = close + 1;
                        } else {
                            index += 1;
                        }
                    } else if (name == "transparentize" || name == "opacify")
                        && next_is(tokens, index + 1, '(')
                    {
                        if let Some(close) = find_matching(tokens, index + 1, '(', ')') {
                            if let Some(ratio) = self.parse_ratio(&tokens[index + 2..close], env) {
                                let ratio = ratio.clamp(0.0, 1.0);
                                if name == "transparentize" {
                                    opacity *= 1.0 - ratio;
                                } else {
                                    opacity = opacity + (1.0 - opacity) * ratio;
                                }
                            }
                            index = close + 1;
                        } else {
                            index += 1;
                        }
                    } else {
                        index += 1;
                    }
                }
                _ => index += 1,
            }
        }
        hex.map(|value| (value, opacity.clamp(0.0, 1.0)))
    }

    fn parse_rgb_args(
        &self,
        args: &CallArgs,
        env: &HashMap<String, Binding>,
    ) -> Option<(String, f64)> {
        if args.positional.len() == 1 {
            if let Some(Token::Text(value)) = args.positional[0].first() {
                let trimmed = value.trim();
                if trimmed.starts_with('#') {
                    return Some((normalize_hex(trimmed), 1.0));
                }
            }
        }
        if args.positional.len() >= 3 {
            let values: Option<Vec<f64>> = args.positional[..3]
                .iter()
                .map(|part| self.parse_scalar(part, env))
                .collect();
            let values = values?;
            let scale = if values.iter().all(|value| *value <= 1.0) {
                255.0
            } else {
                1.0
            };
            let r = (values[0] * scale).round().clamp(0.0, 255.0) as u8;
            let g = (values[1] * scale).round().clamp(0.0, 255.0) as u8;
            let b = (values[2] * scale).round().clamp(0.0, 255.0) as u8;
            let alpha = if let Some(part) = args.positional.get(3) {
                self.parse_ratio(part, env).unwrap_or(1.0)
            } else {
                1.0
            };
            return Some((
                format!("#{:02x}{:02x}{:02x}", r, g, b),
                alpha.clamp(0.0, 1.0),
            ));
        }
        None
    }

    fn parse_ratio(&self, tokens: &[Token], env: &HashMap<String, Binding>) -> Option<f64> {
        let has_percent = tokens
            .iter()
            .any(|token| matches!(token, Token::Punct('%')));
        let value = self.parse_scalar(tokens, env)?;
        if has_percent || value > 1.0 {
            Some(value / 100.0)
        } else {
            Some(value)
        }
    }
}

fn label_from_tokens(tokens: &[Token]) -> Option<String> {
    for token in tokens {
        match token {
            Token::Content(raw) => return Some(decode_content(raw)),
            Token::Text(text) => return Some(text.clone()),
            _ => {}
        }
    }
    None
}

fn decode_content(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(inner) = trimmed
        .strip_prefix('$')
        .and_then(|value| value.strip_suffix('$'))
    {
        return inner.trim().to_string();
    }
    let quoted = extract_quoted_strings(trimmed);
    if !quoted.is_empty() {
        return quoted.join("");
    }
    if let Some(inner) = trimmed
        .strip_prefix("#(")
        .and_then(|value| value.strip_suffix(')'))
    {
        return inner.trim().to_string();
    }
    trimmed.to_string()
}

fn extract_quoted_strings(raw: &str) -> Vec<String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut values = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '"' {
            let (value, next) = lex_string(&chars, index + 1);
            values.push(value);
            index = next;
        } else {
            index += 1;
        }
    }
    values
}

fn expected_label_position(point: &Point, label: &str, position: LabelPosition) -> (f64, f64) {
    let x = point.x as f64 / PX_PER_UNIT;
    let y = -(point.y as f64) / PX_PER_UNIT;
    let radius = point.style.radius.max(1.0) / PX_PER_UNIT;
    let char_count = label.trim().chars().count().max(1) as f64;
    let half_width = char_count * 0.09;
    let half_height = 0.12;
    let gap = 0.16;
    let dx = radius + gap + half_width;
    let dy = radius + gap + half_height;
    match position {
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

fn is_none_value(tokens: &[Token]) -> bool {
    let trimmed = trim_parens(tokens);
    trimmed.len() == 1
        && match &trimmed[0] {
            Token::Ident(value) | Token::Text(value) => value.trim() == "none",
            _ => false,
        }
}

fn token_keyword(tokens: &[Token]) -> Option<String> {
    if tokens.len() != 1 {
        return None;
    }
    match &tokens[0] {
        Token::Ident(value) | Token::Text(value) => Some(value.trim().to_ascii_lowercase()),
        _ => None,
    }
}

fn parse_cap(tokens: &[Token]) -> Option<LineCap> {
    match token_keyword(tokens)?.as_str() {
        "butt" => Some(LineCap::Butt),
        "round" => Some(LineCap::Round),
        "square" => Some(LineCap::Square),
        _ => None,
    }
}

fn parse_join(tokens: &[Token]) -> Option<LineJoin> {
    match token_keyword(tokens)?.as_str() {
        "miter" => Some(LineJoin::Miter),
        "round" => Some(LineJoin::Round),
        "bevel" => Some(LineJoin::Bevel),
        _ => None,
    }
}

fn normalize_hex(color: &str) -> String {
    let trimmed = color.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        if hex.len() == 6 && hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return format!("#{}", hex.to_ascii_lowercase());
        }
        if hex.len() == 3 && hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
            let mut expanded = String::with_capacity(7);
            expanded.push('#');
            for ch in hex.chars() {
                let lower = ch.to_ascii_lowercase();
                expanded.push(lower);
                expanded.push(lower);
            }
            return expanded;
        }
        if hex.len() == 8 && hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return format!("#{}", hex[..6].to_ascii_lowercase());
        }
        if hex.len() == 4 && hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
            let mut expanded = String::with_capacity(7);
            expanded.push('#');
            for ch in hex.chars().take(3) {
                let lower = ch.to_ascii_lowercase();
                expanded.push(lower);
                expanded.push(lower);
            }
            return expanded;
        }
    }
    css_color(trimmed)
        .map(str::to_string)
        .unwrap_or_else(|| "#000000".to_string())
}

fn css_color(name: &str) -> Option<&'static str> {
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "black" => "#000000",
        "white" => "#ffffff",
        "red" => "#ff0000",
        "green" => "#008000",
        "blue" => "#0000ff",
        "yellow" => "#ffff00",
        "orange" => "#ffa500",
        "purple" => "#800080",
        "violet" => "#ee82ee",
        "gray" | "grey" => "#808080",
        "lightgray" | "lightgrey" => "#d3d3d3",
        "darkgray" | "darkgrey" => "#a9a9a9",
        "teal" => "#008080",
        "cyan" | "aqua" => "#00ffff",
        "magenta" | "fuchsia" => "#ff00ff",
        "pink" => "#ffc0cb",
        "brown" => "#a52a2a",
        "lime" => "#00ff00",
        "navy" => "#000080",
        "maroon" => "#800000",
        "olive" => "#808000",
        "silver" => "#c0c0c0",
        "gold" => "#ffd700",
        "indigo" => "#4b0082",
        _ => return None,
    })
}
