//! What both patterns share: the form's fields, the checks on them, and the steps that turn 3D
//! outlines into one solid.

use serde_json::{Value, json};

/// The SolidCraft commands one run may use. The app's default ceiling is 256; the rest is spare.
pub const MAX_COMMANDS: usize = 250;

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

/// The size of the panel: its width along X, its height along Y and the solid behind the relief.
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

/// A coordinate to a hundred-thousandth of a millimetre, so points shared by two outlines are
/// given to SolidCraft as the same number.
pub fn tidy(v: f64) -> f64 {
    let v = (v * 1e5).round() / 1e5;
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
    /// The sketches' Browser keys: their ids as text.
    sketches: Vec<String>,
    features: Vec<Value>,
    surfaces: Vec<String>,
}

impl<'a> Builder<'a> {
    pub fn new(host: &'a mut dyn Host) -> Self {
        Builder { host, sketches: Vec::new(), features: Vec::new(), surfaces: Vec::new() }
    }

    pub fn run(&mut self, command: &str, params: Value) -> Result<Value> {
        self.host.run(command, params)
    }

    /// Opens a 3D sketch and gives its id.
    pub fn sketch_3d(&mut self) -> Result<Value> {
        let reply = self.run("sketch.create3d", json!({}))?;
        self.sketch_id(reply)
    }

    /// Opens a flat sketch at height `z` and gives its id.
    pub fn sketch_flat(&mut self, z: f64) -> Result<Value> {
        let reply = self.run("sketch.create", json!({"plane": "XY", "offset": z}))?;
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

    /// Draws straight 3D lines from point to point and gives their curve ids.
    pub fn lines(&mut self, points: &[Point]) -> Result<Vec<String>> {
        let reply = self.run("sketch.line3d", json!({"points": points}))?;
        names(&reply, "curves", points.len() - 1)
    }

    /// Draws a smooth 3D curve through the points and gives its curve id.
    pub fn spline(&mut self, points: &[Point]) -> Result<String> {
        let reply = self.run("sketch.spline3d", json!({"points": points}))?;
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
