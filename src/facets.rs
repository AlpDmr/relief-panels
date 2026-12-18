//! Faceted relief: a lattice of flat triangles whose cells crowd together around one centre.
//!
//! Every second lattice point is a tip. The points slide along the line from the centre, less and
//! less towards the panel's rim and not at all on it, so the rim stays straight.

use serde_json::{Value, json};

use crate::panel::{Builder, Error, Host, MAX_COMMANDS, Point, Result, Size, length, number, tidy, whole};

/// SolidCraft looks for a sketch's flat outlines in at most 256 planes, one for each pair of lines
/// that meet. A chain of n triangles, corner to corner, has fewer than 5n.
const PLANES_PER_SKETCH: usize = 250;

pub struct Facets {
    size: Size,
    across: usize,
    up: usize,
    /// `(across + 1) * (up + 1)` points, row by row.
    points: Vec<Point>,
    pub smallest_cell: f64,
    pub largest_cell: f64,
    pub deepest: f64,
    pub volume: f64,
}

impl Facets {
    pub fn read(params: &Value) -> Result<Facets> {
        let size = Size::read(params)?;
        let across = whole(params, "cells", 16, 2, 40)?;
        let centre = size.place(params, ("centre_x", 45.0), ("centre_y", 42.0))?;
        let reach = number(params, "reach", 700.0, 10.0, 20_000.0)?;
        let pull = number(params, "pull", 60.0, 0.0, 85.0)? / 100.0;
        let depth = number(params, "depth", 60.0, 5.0, 150.0)? / 100.0;
        let recessed = match params.get("form").and_then(Value::as_str) {
            None | Some("peaks") => false,
            Some("recesses") => true,
            Some(_) => return Err(Error::Field("form", "must be peaks or recesses".into())),
        };
        let up = rows(size, across);
        if commands(across, up) > MAX_COMMANDS {
            let most = (2..across).rev().find(|&n| commands(n, rows(size, n)) <= MAX_COMMANDS);
            return Err(Error::Field(
                "cells",
                match most {
                    Some(n) => format!("too many facets for one run at this panel size: use at most {n} cells across"),
                    None => "the panel is too tall for its width: make it wider or less tall".into(),
                },
            ));
        }

        let at = |i: usize, j: usize| j * (across + 1) + i;
        let rim = |i: usize, j: usize| i == 0 || j == 0 || i == across || j == up;
        let mut flat = Vec::with_capacity((across + 1) * (up + 1));
        for j in 0..=up {
            for i in 0..=across {
                let p = [size.width * i as f64 / across as f64, size.height * j as f64 / up as f64];
                flat.push(if rim(i, j) { p } else { slide(p, centre, size, reach, pull) });
            }
        }
        let span = |a: usize, b: usize| length(flat[a][0] - flat[b][0], flat[a][1] - flat[b][1]);
        let (mut smallest, mut largest, mut deepest) = (f64::INFINITY, 0.0_f64, 0.0_f64);
        let mut points: Vec<Point> = flat.iter().map(|p| [p[0], p[1], 0.0]).collect();
        for j in 1..up {
            for i in 1..across {
                let sides = [at(i - 1, j), at(i + 1, j), at(i, j - 1), at(i, j + 1)];
                let cell = sides.iter().map(|&q| span(at(i, j), q)).sum::<f64>() / 4.0;
                smallest = smallest.min(cell);
                largest = largest.max(cell);
                if (i + j) % 2 == 1 {
                    points[at(i, j)][2] = depth * cell;
                    deepest = deepest.max(depth * cell);
                }
            }
        }
        // The back is at z = 0: peaks stand on the solid behind them, recesses go down to it.
        for p in &mut points {
            let z = if recessed { size.back + deepest - p[2] } else { size.back + p[2] };
            *p = [tidy(p[0]), tidy(p[1]), tidy(z)];
        }
        let mut facets = Facets { size, across, up, points, smallest_cell: smallest, largest_cell: largest, deepest, volume: 0.0 };
        let even = size.width * size.height / facets.count() as f64;
        for (class, cells) in chain_cells(across, up) {
            for cell in cells {
                let triangle = facets.triangle(class, cell);
                // Every facet must face the front, or the relief would fold over itself.
                let area = plan_area(&triangle) * CLASSES[class].sense;
                if area < even * 1e-4 {
                    return Err(Error::Field(
                        "pull",
                        "this much pull folds the facets over each other: lower it, or move the centre away from the rim".into(),
                    ));
                }
                facets.volume += area * triangle.iter().map(|p| p[2]).sum::<f64>() / 3.0;
            }
        }
        Ok(facets)
    }

    pub fn count(&self) -> usize {
        2 * self.across * self.up
    }

    /// From the back to the highest point.
    pub fn thickness(&self) -> f64 {
        self.size.back + self.deepest
    }

    fn point(&self, i: usize, j: usize) -> Point {
        self.points[j * (self.across + 1) + i]
    }

    fn triangle(&self, class: usize, (i, j): (usize, usize)) -> [Point; 3] {
        CLASSES[class].corners.map(|(x, y)| self.point(i + x, j + y))
    }

    /// The facets put into sketches, each small enough for SolidCraft to find all its outlines. A
    /// sketch holds chains of one class: those never touch.
    fn sketches(&self) -> Vec<Vec<Vec<[Point; 3]>>> {
        let chains = chain_cells(self.across, self.up);
        let mut sketches = Vec::new();
        let mut rest = chains.as_slice();
        for size in sketch_sizes(chains.iter().map(|(class, cells)| (*class, cells.len()))) {
            let (here, after) = rest.split_at(size);
            sketches.push(here.iter().map(|(class, cells)| cells.iter().map(|&cell| self.triangle(*class, cell)).collect()).collect());
            rest = after;
        }
        sketches
    }

    pub fn build(&self, host: &mut dyn Host) -> Result<String> {
        let mut panel = Builder::new(host);
        for group in self.sketches() {
            let outlines: Vec<Vec<Point>> = group.iter().map(|chain| round_trip(chain)).collect();
            let sketch = panel.sketch_3d()?;
            for outline in &outlines {
                panel.lines(outline)?;
            }
            panel.finish_sketch()?;
            panel.fill_3d(&sketch, group.iter().map(Vec::len).sum())?;
        }
        let (n, m) = (self.across, self.up);
        let rims: [Vec<Point>; 4] = [
            (0..=n).map(|i| self.point(i, 0)).collect(),
            (0..=m).map(|j| self.point(n, j)).collect(),
            (0..=n).rev().map(|i| self.point(i, m)).collect(),
            (0..=m).rev().map(|j| self.point(0, j)).collect(),
        ];
        let floor = |p: Point| [p[0], p[1], 0.0];
        let back: Vec<Point> = [0, 1, 2, 3, 0].iter().map(|&k: &usize| floor(rims[k][0])).collect();
        // One side a sketch: lines that run over each other, as two sides' upright edges would, are
        // best kept apart.
        for rim in &rims {
            let mut outline = rim.clone();
            outline.extend([floor(rim[rim.len() - 1]), floor(rim[0]), rim[0]]);
            panel.faces(&[outline])?;
        }
        panel.faces(&[back])?;
        panel.close("Faceted relief")
    }

    pub fn report(&self) -> Value {
        json!({
            "facets": self.count(),
            "cells": [self.across, self.up],
            "smallest_cell_mm": tenth(self.smallest_cell),
            "largest_cell_mm": tenth(self.largest_cell),
            "deepest_fold_mm": tenth(self.deepest),
            "thickness_mm": tenth(self.thickness()),
            "area_m2": self.size.width * self.size.height / 1e6,
            "volume_mm3": self.volume.round(),
        })
    }

    pub fn hints(&self) -> Value {
        json!({
            "cells": {"hint": format!("{} facets; cells from {:.0} to {:.0} mm", self.count(), self.smallest_cell, self.largest_cell)},
            "depth": {"hint": format!("Deepest fold {:.1} mm; {:.1} mm thick with the back", self.deepest, self.thickness())},
        })
    }
}

/// Rows of cells as close to square as the panel allows.
fn rows(size: Size, across: usize) -> usize {
    ((size.height * across as f64 / size.width).round() as usize).max(2)
}

fn tenth(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// `p` moved along the line from the centre. Close to the centre lengths shrink by `pull`; the
/// shrinking fades over `reach` and is gone where the line meets the rim. The distance from the
/// centre always grows with the distance before, so points never pass each other.
fn slide(p: [f64; 2], centre: [f64; 2], size: Size, reach: f64, pull: f64) -> [f64; 2] {
    let d = [p[0] - centre[0], p[1] - centre[1]];
    let r = length(d[0], d[1]);
    if r < 1e-9 {
        return p;
    }
    let edge = |d: f64, c: f64, side: f64| {
        if d > 0.0 {
            (side - c) / d
        } else if d < 0.0 {
            -c / d
        } else {
            f64::INFINITY
        }
    };
    let rim = r * edge(d[0], centre[0], size.width).min(edge(d[1], centre[1], size.height));
    let fade = |r: f64| (-(r / reach).powi(2)).exp();
    // Over a reach far beyond the panel `fade` hardly falls: take its limit, 1 - (r / rim)^2.
    let at_rim = fade(rim);
    let weight = if 1.0 - at_rim > 1e-9 { (fade(r) - at_rim) / (1.0 - at_rim) } else { 1.0 - (r / rim).powi(2) };
    let scale = 1.0 - pull * weight;
    [centre[0] + d[0] * scale, centre[1] + d[1] * scale]
}

/// The area of a triangle seen from the front: negative when its corners run clockwise.
fn plan_area([a, b, c]: &[Point; 3]) -> f64 {
    ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2.0
}

/// One of the four kinds of facet. A cell is cut along its diagonal between the two low points, so
/// cells of even and odd place are cut the other way round, and each has a facet on either side.
struct Class {
    /// Whether the cell's place, across plus up, is even (0) or odd (1).
    parity: usize,
    /// The corners, from the cell's lower left point. The first and the last are the low ones.
    corners: [(usize, usize); 3],
    /// The step across to the next cell of a chain, one row up.
    step: isize,
    /// 1 when the corners run anticlockwise, -1 when they run clockwise.
    sense: f64,
}

const CLASSES: [Class; 4] = [
    Class { parity: 0, corners: [(0, 0), (1, 0), (1, 1)], step: 1, sense: 1.0 },
    Class { parity: 0, corners: [(0, 0), (0, 1), (1, 1)], step: 1, sense: -1.0 },
    Class { parity: 1, corners: [(1, 0), (0, 0), (0, 1)], step: -1, sense: -1.0 },
    Class { parity: 1, corners: [(1, 0), (1, 1), (0, 1)], step: -1, sense: 1.0 },
];

/// Every facet, as a class and cells in chains along the cells' diagonals. In a chain each facet's
/// last corner is the next one's first, and that is all they share.
fn chain_cells(across: usize, up: usize) -> Vec<(usize, Vec<(usize, usize)>)> {
    let next = |(i, j): (usize, usize), step: isize| Some((i.checked_add_signed(step).filter(|&i| i < across)?, j + 1)).filter(|&(_, j)| j < up);
    let mut chains = Vec::new();
    for (n, class) in CLASSES.iter().enumerate() {
        for j in 0..up {
            for i in (0..across).filter(|i| (i + j) % 2 == class.parity) {
                let started = j > 0 && i.checked_add_signed(-class.step).is_some_and(|i| i < across);
                if !started {
                    chains.push((n, std::iter::successors(Some((i, j)), |&cell| next(cell, class.step)).collect()));
                }
            }
        }
    }
    chains
}

/// How many of the chains, in order, go into each sketch.
fn sketch_sizes(chains: impl Iterator<Item = (usize, usize)>) -> Vec<usize> {
    let mut sizes = Vec::new();
    let (mut last, mut planes) = (usize::MAX, 0);
    for (class, facets) in chains {
        let need = 5 * facets;
        match sizes.last_mut() {
            Some(size) if last == class && planes + need <= PLANES_PER_SKETCH => {
                *size += 1;
                planes += need;
            }
            _ => {
                sizes.push(1);
                (last, planes) = (class, need);
            }
        }
    }
    sizes
}

/// A chain drawn without lifting the pen: out over the two outer sides of each triangle, and back
/// along the third sides.
fn round_trip(chain: &[[Point; 3]]) -> Vec<Point> {
    let mut points = vec![chain[0][0]];
    points.extend(chain.iter().flat_map(|t| [t[1], t[2]]));
    points.extend(chain.iter().rev().map(|t| t[0]));
    points
}

/// How many commands a lattice takes, from the chains' lengths alone: each runs on until it meets
/// the side or the top of the panel.
fn commands(across: usize, up: usize) -> usize {
    // Each row starts at least one chain, so a tower needs no count.
    if up > MAX_COMMANDS {
        return up;
    }
    let chains = CLASSES.iter().enumerate().flat_map(|(n, class)| {
        let length = move |(i, j): (usize, usize)| (n, (if class.step > 0 { across - i } else { i + 1 }).min(up - j));
        let side = if class.step > 0 { 0 } else { across - 1 };
        let bottom = (0..across).map(|i| (i, 0));
        bottom.chain((1..up).map(move |j| (side, j))).filter(|(i, j)| (i + j) % 2 == class.parity).map(length)
    });
    // A sketch, its chains, its end and its faces; four sides and the back; the stitch, the folder and the sketches' group and hiding.
    sketch_sizes(chains).iter().map(|chains| chains + 3).sum::<usize>() + 5 * 4 + 4
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::tests::Recorder;

    #[test]
    fn the_rim_stays_where_it_is_and_the_lattice_never_folds() {
        for (x, y) in [(5, 5), (50, 50), (95, 5), (45, 42)] {
            for pull in [0, 60, 85] {
                for reach in [50, 700, 20_000] {
                    let f = Facets::read(&json!({"centre_x": x, "centre_y": y, "pull": pull, "reach": reach})).unwrap();
                    for i in 0..=f.across {
                        assert_eq!(f.point(i, 0)[1], 0.0);
                        assert_eq!(f.point(i, f.up)[1], 2400.0);
                        assert_eq!(f.point(i, 0)[2], 20.0);
                    }
                    // Facets that cover the panel once have the panel's area.
                    let area: f64 = f.sketches().iter().flatten().flatten().map(|t| plan_area(t).abs()).sum();
                    assert!((area - 1200.0 * 2400.0).abs() < 1.0, "{x} {y} {pull} {reach}: {area}");
                }
            }
        }
    }

    #[test]
    fn cells_are_smallest_near_the_centre() {
        let even = Facets::read(&json!({"pull": 0})).unwrap();
        assert!((even.smallest_cell - 75.0).abs() < 1e-6 && (even.largest_cell - 75.0).abs() < 1e-6);
        let pulled = Facets::read(&json!({"pull": 60})).unwrap();
        assert!(pulled.smallest_cell < 40.0 && pulled.largest_cell > 90.0);
    }

    #[test]
    fn recesses_go_down_to_the_back_and_no_further() {
        let f = Facets::read(&json!({"form": "recesses"})).unwrap();
        let low = f.points.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        let high = f.points.iter().map(|p| p[2]).fold(0.0, f64::max);
        assert!((low - 20.0).abs() < 1e-4 && (high - f.thickness()).abs() < 1e-4);
    }

    #[test]
    fn chains_hold_every_facet_once_and_share_only_corners() {
        let f = Facets::read(&json!({"cells": 5, "height": 1700})).unwrap();
        let sketches = f.sketches();
        assert_eq!(sketches.iter().flatten().map(Vec::len).sum::<usize>(), f.count());
        for sketch in sketches {
            for (k, chain) in sketch.iter().enumerate() {
                assert!(chain.windows(2).all(|pair| pair[0][2] == pair[1][0]));
                let touches = |p: &Point| sketch[..k].iter().flatten().flatten().any(|q| p == q);
                assert!(!chain.iter().flatten().any(touches));
            }
        }
    }

    #[test]
    fn the_command_count_is_what_a_build_runs() {
        for (cells, height) in [(2, 1200), (5, 1700), (16, 2400)] {
            let f = Facets::read(&json!({"cells": cells, "height": height})).unwrap();
            let mut host = Recorder::default();
            f.build(&mut host).unwrap();
            assert_eq!(host.steps.len(), commands(f.across, f.up));
            assert!(host.steps.len() <= MAX_COMMANDS);
        }
    }

    #[test]
    fn a_tower_too_tall_for_any_cells_is_refused() {
        assert!(matches!(Facets::read(&json!({"width": 50, "height": 10_000})), Err(Error::Field("cells", _))));
    }

    #[test]
    fn too_many_cells_name_the_most_that_fit() {
        let Err(Error::Field("cells", message)) = Facets::read(&json!({"cells": 40})) else { panic!("40 cells were taken") };
        let most: usize = message.split(' ').rev().nth(2).unwrap().parse().unwrap();
        assert!(Facets::read(&json!({"cells": most})).is_ok());
        assert!(Facets::read(&json!({"cells": most + 1})).is_err());
    }
}
