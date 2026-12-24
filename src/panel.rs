//! What both patterns share: the form's fields, the checks on them, and the steps that turn 3D
//! outlines into one solid.

use std::collections::HashSet;

use serde_json::{Value, json};

/// The SolidCraft commands one run may use. The app's default ceiling is 256.
pub const MAX_COMMANDS: usize = 254;

pub type Point = [f64; 3];

/// Why a panel cannot be made.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// A field's value, and what is wrong with it.
    Field(&'static str, String),
    /// A command failed. The host's own error is kept where it was raised.
    Host(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Runs one SolidCraft command and gives its reply.
pub trait Host {
    fn run(&mut self, command: &str, params: Value) -> Result<Value>;

    /// Says how far a long run has come, from 0 to 1.
    fn progress(&mut self, _done: f64, _step: &str) {}
}

/// A number field, or its default when it is left out.
pub fn number(params: &Value, field: &'static str, default: f64, min: f64, max: f64) -> Result<f64> {
    let value = match params.get(field) {
        None | Some(Value::Null) => default,
        Some(value) => value.as_f64().ok_or_else(|| Error::Field(field, "must be a number".into()))?,
    };
    if (min..=max).contains(&value) { Ok(value) } else { Err(Error::Field(field, format!("must be from {min} to {max}"))) }
}

/// A whole-number field, or its default when it is left out.
pub fn whole(params: &Value, field: &'static str, default: usize, min: usize, max: usize) -> Result<usize> {
    let value = number(params, field, default as f64, min as f64, max as f64)?;
    if value.fract() == 0.0 { Ok(value as usize) } else { Err(Error::Field(field, "must be a whole number".into())) }
}

/// The size of the pattern: its width along X, its height along Y and the solid behind the relief.
#[derive(Debug, Clone, Copy)]
pub struct Size {
    pub width: f64,
    pub height: f64,
    pub back: f64,
}

impl Size {
    pub fn read(params: &Value) -> Result<Size> {
        Ok(Size {
            width: number(params, "width", 1200.0, 50.0, 10_000.0)?,
            height: number(params, "height", 2400.0, 50.0, 10_000.0)?,
            back: number(params, "back", 20.0, 1.0, 500.0)?,
        })
    }

    /// A point of the panel's face, from two fields that hold percentages of its width and height.
    pub fn place(&self, params: &Value, across: (&'static str, f64), up: (&'static str, f64)) -> Result<[f64; 2]> {
        Ok([self.width * number(params, across.0, across.1, 5.0, 95.0)? / 100.0, self.height * number(params, up.0, up.1, 5.0, 95.0)? / 100.0])
    }
}

/// The most panels in one wall.
const MAX_PANELS: usize = 24;

/// One panel lying on the ground, or a wall of equal panels standing on it.
///
/// The pattern is worked out for panels that touch. The joints then move the panels apart, so the
/// pattern skips a joint instead of losing a strip to it.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    /// All the panels together, without the joints.
    pub size: Size,
    pub across: usize,
    pub up: usize,
    joint: f64,
    upright: bool,
}

impl Layout {
    /// One panel of the form's size.
    pub fn single(params: &Value) -> Result<Layout> {
        Ok(Layout { size: Size::read(params)?, across: 1, up: 1, joint: 0.0, upright: false })
    }

    /// A wall of the form's size, divided into panels.
    pub fn wall(params: &Value) -> Result<Layout> {
        let wall = Size {
            width: number(params, "width", 3600.0, 50.0, 30_000.0)?,
            height: number(params, "height", 2400.0, 50.0, 10_000.0)?,
            back: number(params, "back", 20.0, 1.0, 500.0)?,
        };
        let across = whole(params, "panels_across", 3, 1, 12)?;
        let up = whole(params, "panels_up", 1, 1, 6)?;
        let joint = number(params, "joint", 3.0, 0.0, 100.0)?;
        if across * up > MAX_PANELS {
            return Err(Error::Field("panels_up", format!("{} panels are too many for one run: use at most {MAX_PANELS}", across * up)));
        }
        let size = Size { width: wall.width - joint * (across - 1) as f64, height: wall.height - joint * (up - 1) as f64, back: wall.back };
        for (field, length) in [("panels_across", size.width / across as f64), ("panels_up", size.height / up as f64)] {
            if length < 50.0 {
                return Err(Error::Field(field, "the panels get smaller than 50 mm: use fewer panels or a larger wall".into()));
            }
        }
        Ok(Layout { size, across, up, joint, upright: true })
    }

    pub fn panel(&self) -> Size {
        Size { width: self.size.width / self.across as f64, height: self.size.height / self.up as f64, back: self.size.back }
    }

    /// Whether this is a wall.
    pub fn upright(&self) -> bool {
        self.upright
    }

    pub fn count(&self) -> usize {
        self.across * self.up
    }

    /// Builds the panels one after another, from the bottom left. `build` draws the panel of a
    /// column and a row, in the pattern's coordinates.
    pub fn each(&self, host: &mut dyn Host, name: &str, build: impl Fn(Builder, (usize, usize), &str) -> Result<String>) -> Result<Vec<String>> {
        let mut bodies = Vec::new();
        for row in 0..self.up {
            for column in 0..self.across {
                let name = if self.upright { format!("{name} {}-{}", column + 1, row + 1) } else { name.to_owned() };
                // A report counts as a command, and a single panel has none to spare.
                if self.upright {
                    host.progress(bodies.len() as f64 / self.count() as f64, &name);
                }
                let shift = [self.joint * column as f64, self.joint * row as f64];
                bodies.push(build(Builder::new(host, shift, self.upright), (column, row), &name)?);
            }
        }
        Ok(bodies)
    }

    /// The hints every wall has.
    pub fn hints(&self) -> Value {
        let panel = self.panel();
        json!({"panels_across": {"hint": format!("{} panels of {:.1} × {:.1} mm", self.count(), panel.width, panel.height)}})
    }

    pub fn report(&self) -> Value {
        let panel = self.panel();
        json!({
            "panels": self.count(),
            "panel_mm": [tenth(panel.width), tenth(panel.height)],
            "area_m2": self.size.width * self.size.height / 1e6,
        })
    }
}

/// A figure to a tenth, as reports give it.
pub fn tenth(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// One object with the keys of both.
pub fn merged(mut a: Value, b: Value) -> Value {
    if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
    a
}

/// A coordinate to a millionth of a micrometre, so points shared by two outlines are given to
/// SolidCraft as the same number. Anything coarser tilts facets that should share a plane by about
/// as much as SolidCraft's own tolerance, and the stitch then finds gaps between them.
pub fn tidy(v: f64) -> f64 {
    let v = (v * 1e9).round() / 1e9;
    if v == 0.0 { 0.0 } else { v }
}

/// The length of a flat vector. `f64::hypot` guards against overflow at many times the cost, and
/// the form's live figures have a small budget.
pub fn length(x: f64, y: f64) -> f64 {
    (x * x + y * y).sqrt()
}

/// Runs the commands, and remembers the surfaces and timeline features on the way to one solid.
pub struct Builder<'a> {
    host: &'a mut dyn Host,
    shift: [f64; 2],
    upright: bool,
    /// The sketches' Browser keys: their ids as text.
    sketches: Vec<String>,
    features: Vec<Value>,
    surfaces: Vec<String>,
}

impl<'a> Builder<'a> {
    fn new(host: &'a mut dyn Host, shift: [f64; 2], upright: bool) -> Self {
        Builder { host, shift, upright, sketches: Vec::new(), features: Vec::new(), surfaces: Vec::new() }
    }

    pub fn run(&mut self, command: &str, params: Value) -> Result<Value> {
        self.host.run(command, params)
    }

    /// Where a point of the pattern lies in the design. An upright panel's back is at Y 0 and its
    /// relief faces the front.
    fn place(&self, [x, y, z]: Point) -> Point {
        let (x, y) = (x + self.shift[0], y + self.shift[1]);
        if self.upright { [x, -z, y] } else { [x, y, z] }.map(tidy)
    }

    /// Opens a 3D sketch and gives its id.
    pub fn sketch_3d(&mut self) -> Result<Value> {
        let reply = self.run("sketch.create3d", json!({}))?;
        self.sketch_id(reply)
    }

    /// Opens a flat sketch at height `z` and gives its id.
    pub fn sketch_flat(&mut self, z: f64) -> Result<Value> {
        let up = if self.upright { [0, 0, 1] } else { [0, 1, 0] };
        let plane = json!({"origin": self.place([0.0, 0.0, z]), "x_dir": [1, 0, 0], "y_dir": up});
        let reply = self.run("sketch.create", json!({"plane": plane}))?;
        self.sketch_id(reply)
    }

    fn sketch_id(&mut self, reply: Value) -> Result<Value> {
        let id = reply.get("sketch").filter(|id| id.is_u64()).cloned().ok_or_else(|| Error::Host("the new sketch has no id".into()))?;
        self.sketches.push(id.to_string());
        self.features.push(id.clone());
        Ok(id)
    }

    pub fn finish_sketch(&mut self) -> Result<()> {
        self.run("sketch.finish", json!({})).map(drop)
    }

    fn placed(&self, points: &[Point]) -> Vec<Point> {
        points.iter().map(|&p| self.place(p)).collect()
    }

    /// Draws straight 3D lines from point to point and gives their curve ids.
    pub fn lines(&mut self, points: &[Point]) -> Result<Vec<String>> {
        let reply = self.run("sketch.line3d", json!({"points": self.placed(points)}))?;
        names(&reply, "curves", points.len() - 1)
    }

    /// Draws a smooth 3D curve through the points and gives its curve id.
    pub fn spline(&mut self, points: &[Point]) -> Result<String> {
        let reply = self.run("sketch.spline3d", json!({"points": self.placed(points)}))?;
        names(&reply, "curves", 1).map(|mut ids| ids.remove(0))
    }

    /// Draws a closed outline of straight lines in a flat sketch and gives its curve ids.
    pub fn outline(&mut self, corners: &[[f64; 2]]) -> Result<Vec<String>> {
        let reply = self.run("sketch.line", json!({"points": corners, "closed": true}))?;
        names(&reply["created"], "curves", corners.len())
    }

    /// Runs a command that makes surfaces, and keeps them for the final stitch.
    pub fn surface(&mut self, command: &str, params: Value, count: usize) -> Result<()> {
        let reply = self.run(command, params)?;
        self.feature(&reply);
        self.surfaces.extend(names(&reply, "created_bodies", count)?);
        Ok(())
    }

    /// Fills the `count` flat outlines of a 3D sketch whose outlines may share a plane. SolidCraft
    /// lists an outline once for every plane it finds it in, and outlines that lie in almost the
    /// same plane give it several, so the repeats are left out here.
    pub fn fill_each_3d(&mut self, sketch: &Value, count: usize) -> Result<()> {
        let reply = self.run("sketch.inspect", json!({"sketch": sketch}))?;
        let mut seen = HashSet::new();
        let mut loops = Vec::new();
        for (index, outline) in reply["profiles_3d"].as_array().into_iter().flatten().enumerate() {
            let mut curves: Vec<&str> = outline["curves"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            curves.sort_unstable();
            if seen.insert(curves) {
                loops.push(index);
            }
        }
        if loops.len() != count {
            return Err(Error::Host(format!("SolidCraft found {} of the {count} facets in a sketch", loops.len())));
        }
        self.surface("surface.patch", json!({"sketch": sketch, "profiles_3d": loops}), count)
    }

    /// Fills the first `count` flat outlines of a 3D sketch.
    pub fn fill_3d(&mut self, sketch: &Value, count: usize) -> Result<()> {
        let loops: Vec<usize> = (0..count).collect();
        self.surface("surface.patch", json!({"sketch": sketch, "profiles_3d": loops}), count)
    }

    /// A sketch of closed 3D outlines, each filled with a flat face.
    pub fn faces(&mut self, outlines: &[Vec<Point>]) -> Result<()> {
        let sketch = self.sketch_3d()?;
        for outline in outlines {
            self.lines(outline)?;
        }
        self.finish_sketch()?;
        self.fill_3d(&sketch, outlines.len())
    }

    /// Sews the surfaces into one solid, and tidies up after the build: its sketches go hidden into
    /// one Browser group, its steps into one timeline folder.
    pub fn close(mut self, name: &str) -> Result<String> {
        let reply = self.run("surface.stitch", json!({"bodies": self.surfaces, "body_name": name}))?;
        self.feature(&reply);
        if let Some(warning) = reply.get("warning").and_then(Value::as_str) {
            return Err(Error::Host(format!("the panel's faces did not close into a solid: {warning}")));
        }
        let body = names(&reply, "created_bodies", 1)?.remove(0);
        let features = std::mem::take(&mut self.features);
        self.run("timeline.group", json!({"name": body, "features": features}))?;
        self.run("browser.group", json!({"folder": "sketches", "name": body, "items": self.sketches}))?;
        self.run("browser.visibility", json!({"items": self.sketches, "visible": false}))?;
        Ok(body)
    }

    fn feature(&mut self, reply: &Value) {
        if let Some(id) = reply.get("feature").filter(|id| id.is_u64()) {
            self.features.push(id.clone());
        }
    }
}

/// The `count` names a reply lists under `key`.
fn names(reply: &Value, key: &str, count: usize) -> Result<Vec<String>> {
    let names: Vec<String> = reply[key].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect();
    if names.len() == count { Ok(names) } else { Err(Error::Host(format!("SolidCraft made {} {key} where the panel needs {count}", names.len()))) }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Answers as SolidCraft does, and keeps every command.
    #[derive(Default)]
    pub struct Recorder {
        pub steps: Vec<(String, Value)>,
        curves: usize,
    }

    impl Host for Recorder {
        fn run(&mut self, command: &str, params: Value) -> Result<Value> {
            let id = self.steps.len() + 1;
            let mut many = |n: usize| -> Vec<String> {
                (0..n)
                    .map(|_| {
                        self.curves += 1;
                        format!("n{}", self.curves)
                    })
                    .collect()
            };
            let points = params["points"].as_array().map_or(0, Vec::len);
            let reply = match command {
                "sketch.create3d" | "sketch.create" => json!({"sketch": id}),
                "sketch.line3d" => json!({"curves": many(points - 1)}),
                "sketch.spline3d" => json!({"curves": many(1)}),
                "sketch.line" => json!({"created": {"curves": many(points)}}),
                // As SolidCraft may, list every facet twice. A chain of n facets has 3n lines.
                "sketch.inspect" => {
                    let lines = self.steps.iter().rev().take_while(|(c, _)| c != "sketch.create3d").filter(|(c, _)| c == "sketch.line3d");
                    let facets: usize = lines.map(|(_, p)| p["points"].as_array().unwrap().len() / 3).sum();
                    let outline = |n: usize| json!({"curves": [format!("a{n}"), format!("b{n}")]});
                    json!({"profiles_3d": (0..2 * facets).map(|n| outline(n / 2)).collect::<Vec<_>>()})
                }
                "surface.patch" => {
                    // A flat sketch fills every outline drawn in it: its patterned ones too.
                    let flat = self.steps.iter().rev().take_while(|(c, _)| c != "sketch.create").fold(0, |n, (c, p)| match c.as_str() {
                        "sketch.line" => n + 1,
                        "sketch.pattern.rectangular" => n + p["count"].as_u64().unwrap() as usize - 1,
                        _ => n,
                    });
                    json!({"feature": id, "created_bodies": many(params["profiles_3d"].as_array().map_or(flat, Vec::len))})
                }
                "surface.loft" | "surface.stitch" => json!({"feature": id, "created_bodies": many(1), "warning": null}),
                _ => json!({}),
            };
            self.steps.push((command.to_owned(), params));
            Ok(reply)
        }
    }

    #[test]
    fn numbers_take_their_default_and_keep_their_range() {
        assert_eq!(number(&json!({}), "width", 12.0, 1.0, 20.0), Ok(12.0));
        assert_eq!(number(&json!({"width": null}), "width", 12.0, 1.0, 20.0), Ok(12.0));
        assert_eq!(number(&json!({"width": 21}), "width", 12.0, 1.0, 20.0), Err(Error::Field("width", "must be from 1 to 20".into())));
        assert!(number(&json!({"width": "wide"}), "width", 12.0, 1.0, 20.0).is_err());
        assert!(whole(&json!({"count": 3.5}), "count", 4, 1, 9).is_err());
    }
}
