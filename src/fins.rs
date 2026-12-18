//! Wave fins: upright fins on a flat back. A fin's foot is straight; its front edge sways with
//! rings that spread from one or two centres. Straight lines run from foot to front, so each side
//! is a ruled surface.

use std::f64::consts::TAU;

use serde_json::{Value, json};

use crate::panel::{Builder, Error, Host, Layout, Point, Result, Size, length, number, tenth, tidy, whole};

/// The most fins whose commands fit in one run.
const MAX_FINS: usize = 40;
/// Fins drawn in one sketch. Drawing slows down as a sketch fills up.
const FINS_PER_SKETCH: usize = 6;
/// Points along one wave of a front edge. A smooth curve through 8 strays from the true wave by
/// about a thousandth of its height.
const POINTS_PER_WAVE: f64 = 8.0;
/// The most waves over the panel's height.
const MAX_WAVES: f64 = 30.0;
/// How much deeper a fin gets on a crest, and shallower in a trough.
const SWELL: f64 = 0.15;
/// The part of the space beside a fin that its front edge may use.
const ROOM: f64 = 0.9;

/// The checked values of a form, before the fins are worked out.
pub struct Plan {
    layout: Layout,
    /// Fins of one panel.
    count: usize,
    thickness: f64,
    depth: f64,
    wave: f64,
    sway: f64,
    centres: Vec<[f64; 2]>,
}

impl Plan {
    pub fn read(params: &Value, layout: Layout) -> Result<Plan> {
        let panel = layout.panel();
        let count = whole(params, "fins", 30, 3, MAX_FINS)?;
        let thickness = number(params, "thickness", 11.0, 0.5, 500.0)?;
        let wave = number(params, "wave", 200.0, 5.0, 10_000.0)?;
        let mut centres = vec![layout.size.place(params, ("centre_x", 33.0), ("centre_y", 34.0))?];
        if params.get("second").and_then(Value::as_bool).unwrap_or(true) {
            centres.push(layout.size.place(params, ("second_x", 70.0), ("second_y", 62.0))?);
        }
        let most = panel.width / count as f64 * 0.8;
        if thickness > most {
            return Err(Error::Field(
                "thickness",
                format!("{count} fins this thick leave too little space between them: use at most {most:.1} mm, or fewer fins"),
            ));
        }
        if panel.height / wave > MAX_WAVES {
            let least = (panel.height / MAX_WAVES).ceil();
            return Err(Error::Field("wave", format!("the rings are too close together for this height: use at least {least:.0} mm")));
        }
        Ok(Plan {
            layout,
            count,
            thickness,
            depth: number(params, "depth", 80.0, 1.0, 1000.0)?,
            wave,
            sway: number(params, "sway", 100.0, 0.0, 100.0)? / 100.0,
            centres,
        })
    }

    /// Steps along one panel's height from point to point of a front edge.
    fn steps(&self) -> usize {
        ((self.layout.panel().height / self.wave * POINTS_PER_WAVE).ceil() as usize).clamp(8, 400)
    }

    /// How many points of front edges have to be worked out.
    pub fn points(&self) -> usize {
        self.count * self.steps() * self.layout.count() * self.centres.len()
    }

    /// What can be said of the fins without working them out.
    pub fn hints(&self) -> Value {
        json!({"fins": {"hint": format!("{} fins side by side", self.count * self.layout.across)}})
    }

    pub fn fins(self) -> Fins {
        let Layout { size, across, up, .. } = self.layout;
        let Plan { thickness, depth, .. } = self;
        let pitch = size.width / (self.count * across) as f64;
        let steps = self.steps() * up;
        let room = (pitch - thickness) / 2.0 * ROOM * self.sway;
        let fins: Vec<(f64, Vec<Point>)> = (0..self.count * across)
            .map(|i| {
                let x = (i as f64 + 0.5) * pitch;
                let front = (0..=steps)
                    .map(|k| {
                        let y = size.height * k as f64 / steps as f64;
                        let ring = rings(x, y, &self.centres, self.wave);
                        [x + room * ring, y, depth * (1.0 + SWELL * ring)]
                    })
                    .collect();
                (x, front)
            })
            .collect();

        let step = size.height / steps as f64;
        let (mut thinnest, mut gap, mut deepest, mut volume) = (thickness, pitch - thickness, 0.0_f64, size.width * size.height * size.back);
        for (n, (x, front)) in fins.iter().enumerate() {
            for (k, p) in front.iter().enumerate() {
                let (before, after) = (front[k.saturating_sub(1)], front[(k + 1).min(steps)]);
                let run = after[1] - before[1];
                let sway = p[0] - x;
                // How far a side leans along the fin and out from the wall, at its front edge.
                let along = (after[0] - before[0]) / run - sway / p[2] * (after[2] - before[2]) / run;
                let out = sway / p[2];
                thinnest = thinnest.min(thickness / (1.0 + along * along + out * out).sqrt());
                deepest = deepest.max(p[2]);
                volume += thickness * p[2] * step * if k == 0 || k == steps { 0.5 } else { 1.0 };
                if let Some((x2, next)) = fins.get(n + 1) {
                    let z = p[2].min(next[k][2]);
                    let side = |x: f64, q: Point| x + (q[0] - x) * z / q[2];
                    gap = gap.min(side(*x2, next[k]) - side(*x, *p) - thickness);
                }
            }
        }
        Fins { plan: self, fins, thinnest, narrowest_gap: gap, deepest, volume }
    }
}

pub struct Fins {
    plan: Plan,
    /// For each fin of all the panels together, the middle of its foot and the middle of its front
    /// edge from bottom to top.
    fins: Vec<(f64, Vec<Point>)>,
    pub thinnest: f64,
    pub narrowest_gap: f64,
    pub deepest: f64,
    pub volume: f64,
}

impl Fins {
    pub fn thickness(&self) -> f64 {
        self.plan.layout.size.back + self.deepest
    }

    pub fn build(&self, host: &mut dyn Host) -> Result<Vec<String>> {
        self.plan.layout.each(host, "Wave fins", |panel, at, name| self.build_panel(panel, at, name))
    }

    fn build_panel(&self, mut panel: Builder, (column, row): (usize, usize), name: &str) -> Result<String> {
        let Size { width, height, back } = self.plan.layout.panel();
        let (left, right) = (width * column as f64, width * (column + 1) as f64);
        let (bottom, top) = (height * row as f64, height * (row + 1) as f64);
        let half = self.plan.thickness / 2.0;
        let steps = self.plan.steps();
        let fins: Vec<(f64, &[Point])> = self.fins[self.plan.count * column..self.plan.count * (column + 1)]
            .iter()
            .map(|(x, front)| (*x, &front[steps * row..=steps * (row + 1)]))
            .collect();
        let foot = |x: f64, side: f64, y: f64| [x + side * half, y, back];
        let front = |p: &Point, side: f64| [p[0] + side * half, p[1], back + p[2]];

        // The sides and the front of every fin.
        for group in fins.chunks(FINS_PER_SKETCH) {
            let sketch = panel.sketch_3d()?;
            // All the feet in one go: up one side of a fin, down its other side, on to the next.
            let path: Vec<Point> =
                group.iter().flat_map(|(x, _)| [foot(*x, -1.0, bottom), foot(*x, -1.0, top), foot(*x, 1.0, top), foot(*x, 1.0, bottom)]).collect();
            let feet = panel.lines(&path)?;
            let mut edges = Vec::new();
            for (n, (_, middle)) in group.iter().enumerate() {
                let mut draw = |side: f64| panel.spline(&middle.iter().map(|p| front(p, side)).collect::<Vec<_>>());
                let (left, right) = (draw(-1.0)?, draw(1.0)?);
                edges.push([feet[4 * n].clone(), left, right, feet[4 * n + 2].clone()]);
            }
            panel.finish_sketch()?;
            for pair in edges.iter().flat_map(|edges| edges.windows(2)) {
                let section = |curve: &String| json!({"sketch": sketch, "curves": [curve]});
                panel.surface("surface.loft", json!({"sections": [section(&pair[0]), section(&pair[1])]}), 1)?;
            }
        }

        // The bottom and the top: the back's edge with the end of every fin.
        for (y, end) in [(bottom, 0), (top, steps)] {
            let mut outline = vec![[left, y, 0.0], [right, y, 0.0], [right, y, back]];
            for (x, middle) in fins.iter().rev() {
                let p = &middle[end];
                outline.extend([foot(*x, 1.0, y), front(p, 1.0), front(p, -1.0), foot(*x, -1.0, y)]);
            }
            outline.extend([[left, y, back], [left, y, 0.0]]);
            panel.faces(&[outline])?;
        }

        // The two upright sides, the back, and the wall between the fins.
        let side = |x: f64| vec![[x, bottom, 0.0], [x, top, 0.0], [x, top, back], [x, bottom, back], [x, bottom, 0.0]];
        panel.faces(&[side(left), side(right)])?;
        let strip = |from: f64, to: f64| [[from, bottom], [to, bottom], [to, top], [from, top]].map(|p| p.map(tidy));
        let sketch = panel.sketch_flat(0.0)?;
        panel.outline(&strip(left, right))?;
        panel.finish_sketch()?;
        panel.surface("surface.patch", json!({"sketch": sketch}), 1)?;

        let sketch = panel.sketch_flat(back)?;
        let (first, second, last) = (fins[0].0, fins[1].0, fins[fins.len() - 1].0);
        panel.outline(&strip(left, first - half))?;
        panel.outline(&strip(last + half, right))?;
        let gap = panel.outline(&strip(first + half, second - half))?;
        panel.run("sketch.pattern.rectangular", json!({"entities": gap, "count": fins.len() - 1, "spacing": second - first}))?;
        panel.finish_sketch()?;
        panel.surface("surface.patch", json!({"sketch": sketch}), fins.len() + 1)?;
        panel.close(name)
    }

    pub fn report(&self) -> Value {
        json!({
            "fins": self.fins.len(),
            "thinnest_mm": tenth(self.thinnest),
            "narrowest_gap_mm": tenth(self.narrowest_gap),
            "deepest_fin_mm": tenth(self.deepest),
            "thickness_mm": tenth(self.thickness()),
            "volume_mm3": self.volume.round(),
        })
    }

    pub fn hints(&self) -> Value {
        json!({
            "thickness": {"hint": format!("About {:.1} mm at the thinnest, where a fin leans most", self.thinnest)},
            "depth": {"hint": format!("Deepest fin {:.1} mm; {:.1} mm thick with the back", self.deepest, self.thickness())},
            "sway": {"hint": format!("Narrowest gap between fins {:.1} mm", self.narrowest_gap)},
        })
    }
}

/// How high the rings stand at a point, from -1 in a trough to 1 on a crest. Rings of two centres
/// add up and cancel out, and all fade with the distance.
fn rings(x: f64, y: f64, centres: &[[f64; 2]], wave: f64) -> f64 {
    let sum: f64 = centres
        .iter()
        .map(|c| {
            let waves = length(x - c[0], y - c[1]) / wave;
            (TAU * waves).cos() / (1.0 + (waves / 3.5).powi(2))
        })
        .sum();
    // Two crests together would stand at 2: ease the sum back under 1, and leave a single centre's
    // rings as they are.
    if centres.len() == 1 { sum } else { sum / (1.0 + sum * sum).sqrt() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::MAX_COMMANDS;
    use crate::panel::tests::Recorder;

    fn single(params: Value) -> Result<Fins> {
        Ok(Plan::read(&params, Layout::single(&params)?)?.fins())
    }

    #[test]
    fn fins_never_touch_even_at_full_sway() {
        for wave in [80, 200, 1000] {
            for x in [5, 33, 95] {
                let f = single(json!({"fins": 36, "sway": 100, "wave": wave, "centre_x": x})).unwrap();
                assert!(f.narrowest_gap >= (1200.0 / 36.0 - 11.0) * 0.09, "{wave} {x}: {}", f.narrowest_gap);
                let (first, last) = (&f.fins[0], &f.fins[35]);
                assert!(first.1.iter().all(|p| p[0] - 5.5 > 0.0) && last.1.iter().all(|p| p[0] + 5.5 < 1200.0));
            }
        }
    }

    #[test]
    fn still_fins_are_as_thick_as_asked() {
        let f = single(json!({"sway": 0})).unwrap();
        assert_eq!(f.thinnest, 11.0);
        assert!(single(json!({"sway": 100})).unwrap().thinnest < 11.0);
    }

    #[test]
    fn the_most_fins_still_fit_in_one_run() {
        let f = single(json!({"fins": MAX_FINS})).unwrap();
        let mut host = Recorder::default();
        f.build(&mut host).unwrap();
        assert!(host.steps.len() <= MAX_COMMANDS, "{}", host.steps.len());
    }

    #[test]
    fn crowded_fins_and_short_waves_are_refused_at_their_field() {
        assert!(matches!(single(json!({"fins": 36, "thickness": 30})), Err(Error::Field("thickness", _))));
        assert!(matches!(single(json!({"wave": 20})), Err(Error::Field("wave", _))));
        assert!(matches!(single(json!({"fins": 41})), Err(Error::Field("fins", _))));
    }

    #[test]
    fn a_wall_is_one_pattern_cut_into_panels() {
        let params = json!({"panels_up": 2, "fins": 10, "joint": 4});
        let wall = Plan::read(&params, Layout::wall(&params).unwrap()).unwrap().fins();
        assert_eq!(wall.fins.len(), 30);
        let mut host = Recorder::default();
        let names = wall.build(&mut host).unwrap();
        assert_eq!(names.len(), 6);
        // The panels stand on the ground behind Y 0 and fill the wall from edge to edge.
        let points: Vec<Point> = host
            .steps
            .iter()
            .filter(|(c, _)| c.ends_with("line3d"))
            .flat_map(|(_, p)| serde_json::from_value::<Vec<Point>>(p["points"].clone()).unwrap())
            .collect();
        let range = |axis: usize| points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[axis]), b.max(p[axis])));
        assert_eq!((range(0), range(2)), ((0.0, 3600.0), (0.0, 2400.0)));
        assert_eq!(range(1).1, 0.0);
        assert!((range(1).0 + wall.thickness()).abs() < 1e-4);
    }
}
