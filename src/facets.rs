//! Faceted relief: a lattice of flat triangles whose cells crowd together around one centre.
//!
//! Every second lattice point is a tip. The points slide along the line from the centre, less and
//! less towards the panel's rim and not at all on it, so the rim stays straight.

use serde_json::{Value, json};

use crate::panel::{Builder, Error, Host, Layout, MAX_COMMANDS, Point, Result, Size, length, number, tenth, tidy, whole};

/// SolidCraft looks for a sketch's flat outlines in at most 256 planes, one for each pair of lines
/// that meet. A chain of n triangles, corner to corner, has fewer than 5n.
const PLANES_PER_SKETCH: usize = 250;

/// The step in which points leave the even lattice, in mm and as a share of an even cell; the
/// smaller one counts. Far from the centre the pull fades to nearly nothing, and facets that are
/// almost, but not quite, in one plane don't stitch: with steps they are in one plane or clearly not.
const STEP_MM: f64 = 0.5;
const STEP_OF_CELL: f64 = 0.02;

/// The checked values of a form, before the lattice is worked out.
pub struct Plan {
    layout: Layout,
    /// Cells of one panel.
    cells: [usize; 2],
    centre: [f64; 2],
    reach: f64,
    pull: f64,
    depth: f64,
    recessed: bool,
}

impl Plan {
    pub fn read(params: &Value, layout: Layout) -> Result<Plan> {
        let across = whole(params, "cells", 16, 2, 40)?;
        let panel = layout.panel();
        let up = rows(panel, across);
        if commands(across, up) > MAX_COMMANDS {
            let most = (2..across).rev().find(|&n| commands(n, rows(panel, n)) <= MAX_COMMANDS);
            return Err(Error::Field(
                "cells",
                match most {
                    Some(n) => format!("too many facets for one panel of this size: use at most {n} cells across"),
                    None => "the panel is too tall for its width: make it wider or less tall".into(),
                },
            ));
        }
        Ok(Plan {
            layout,
            cells: [across, up],
            centre: layout.size.place(params, ("centre_x", 45.0), ("centre_y", 42.0))?,
            reach: number(params, "reach", 700.0, 10.0, 20_000.0)?,
            pull: number(params, "pull", 60.0, 0.0, 85.0)? / 100.0,
            depth: number(params, "depth", 60.0, 5.0, 150.0)? / 100.0,
            recessed: match params.get("form").and_then(Value::as_str) {
                None | Some("peaks") => false,
                Some("recesses") => true,
                Some(_) => return Err(Error::Field("form", "must be peaks or recesses".into())),
            },
        })
    }

    pub fn facets(&self) -> usize {
        2 * self.cells[0] * self.cells[1] * self.layout.count()
    }

    /// What can be said of the lattice without working it out.
    pub fn hints(&self) -> Value {
        json!({"cells": {"hint": format!("{} facets", self.facets())}})
    }

    /// The size of a cell of the even lattice: the mean of its width and height.
    fn even_cell(&self) -> f64 {
        let panel = self.layout.panel();
        (panel.width / self.cells[0] as f64 + panel.height / self.cells[1] as f64) / 2.0
    }

    fn step(&self) -> f64 {
        STEP_MM.min(self.even_cell() * STEP_OF_CELL)
    }

    /// The lattice points of all the panels, row by row, before they are raised.
    fn flat(&self) -> Vec<[f64; 2]> {
        let Layout { size, across, up, .. } = self.layout;
        let [n, m] = self.cells;
        let (columns, rows) = (n * across, m * up);
        let mut free = Vec::with_capacity((columns + 1) * (rows + 1));
        for j in 0..=rows {
            for i in 0..=columns {
                let p = [size.width * i as f64 / columns as f64, size.height * j as f64 / rows as f64];
                let rim = i == 0 || j == 0 || i == columns || j == rows;
                free.push(if rim { p } else { slide(p, self.centre, size, self.reach, self.pull) });
            }
        }
        // Each row and each column is stretched evenly between two joints, so the panels keep
        // straight edges and their points keep their order.
        let at = |i: usize, j: usize| free[j * (columns + 1) + i];
        let panel = self.layout.panel();
        let fit = |v: f64, from: f64, to: f64, k: usize, length: f64| (k as f64 + (v - from) / (to - from)) * length;
        let step = self.step();
        let mut flat = Vec::with_capacity(free.len());
        for j in 0..=rows {
            for i in 0..=columns {
                let (k, l) = ((i / n).min(across - 1), (j / m).min(up - 1));
                let p = at(i, j);
                let x = fit(p[0], at(k * n, j)[0], at((k + 1) * n, j)[0], k, panel.width);
                let y = fit(p[1], at(i, l * m)[1], at(i, (l + 1) * m)[1], l, panel.height);
                flat.push([in_steps(x, size.width * i as f64 / columns as f64, step), in_steps(y, size.height * j as f64 / rows as f64, step)]);
            }
        }
        flat
    }

    pub fn lattice(self) -> Result<Facets> {
        let size = self.layout.size;
        let (across, up) = (self.cells[0] * self.layout.across, self.cells[1] * self.layout.up);
        let at = |i: usize, j: usize| j * (across + 1) + i;
        let flat = self.flat();
        let (step, even_height) = (self.step(), self.depth * self.even_cell());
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
                    let height = in_steps(self.depth * cell, even_height, step);
                    points[at(i, j)][2] = height;
                    deepest = deepest.max(height);
                }
            }
        }
        // The back is at z = 0: peaks stand on the solid behind them, recesses go down to it.
        for p in &mut points {
            let z = if self.recessed { size.back + deepest - p[2] } else { size.back + p[2] };
            *p = [tidy(p[0]), tidy(p[1]), tidy(z)];
        }
        let even = size.width * size.height / self.facets() as f64;
        let mut facets = Facets { plan: self, points, smallest_cell: smallest, largest_cell: largest, deepest, volume: 0.0 };
        for j in 0..up {
            for i in 0..across {
                for class in CLASSES.iter().filter(|class| class.parity == (i + j) % 2) {
                    let triangle = facets.triangle(class, (i, j));
                    // Every facet must face the front, or the relief would fold over itself.
                    let area = plan_area(&triangle) * class.sense;
                    if area < even * 1e-4 {
                        return Err(Error::Field(
                            "pull",
                            "this much pull folds the facets over each other: lower it, or move the centre away from the rim".into(),
                        ));
                    }
                    facets.volume += area * triangle.iter().map(|p| p[2]).sum::<f64>() / 3.0;
                }
            }
        }
        Ok(facets)
    }
}

pub struct Facets {
    plan: Plan,
    /// The lattice points of all the panels together, row by row.
    points: Vec<Point>,
    pub smallest_cell: f64,
    pub largest_cell: f64,
    pub deepest: f64,
    pub volume: f64,
}

impl Facets {
    /// From the back to the highest point.
    pub fn thickness(&self) -> f64 {
        self.plan.layout.size.back + self.deepest
    }

    fn point(&self, i: usize, j: usize) -> Point {
        self.points[j * (self.plan.cells[0] * self.plan.layout.across + 1) + i]
    }

    fn triangle(&self, class: &Class, (i, j): (usize, usize)) -> [Point; 3] {
        class.corners.map(|(x, y)| self.point(i + x, j + y))
    }

    /// The facets of one panel, whose first cell is `from`, put into sketches. Each is small enough
    /// for SolidCraft to find all its outlines. A sketch holds chains of one class: those never
    /// touch.
    fn sketches(&self, from: [usize; 2]) -> Vec<Vec<Vec<[Point; 3]>>> {
        let chains = chain_cells(self.plan.cells, (from[0] + from[1]) % 2);
        let mut sketches = Vec::new();
        let mut rest = chains.as_slice();
        for size in sketch_sizes(chains.iter().map(|(class, cells)| (*class, cells.len()))) {
            let (here, after) = rest.split_at(size);
            let chain = |(class, cells): &(usize, Vec<(usize, usize)>)| {
                cells.iter().map(|&(i, j)| self.triangle(&CLASSES[*class], (from[0] + i, from[1] + j))).collect()
            };
            sketches.push(here.iter().map(chain).collect());
            rest = after;
        }
        sketches
    }

    pub fn build(&self, host: &mut dyn Host) -> Result<Vec<String>> {
        self.plan.layout.each(host, "Faceted relief", |panel, at, name| self.build_panel(panel, at, name))
    }

    fn build_panel(&self, mut panel: Builder, (column, row): (usize, usize), name: &str) -> Result<String> {
        let [n, m] = self.plan.cells;
        let from = [column * n, row * m];
        for group in self.sketches(from) {
            let sketch = panel.sketch_3d()?;
            for chain in &group {
                panel.lines(&round_trip(chain))?;
            }
            panel.finish_sketch()?;
            panel.fill_each_3d(&sketch, group.iter().map(Vec::len).sum())?;
        }
        let point = |i: usize, j: usize| self.point(from[0] + i, from[1] + j);
        let rims: [Vec<Point>; 4] = [
            (0..=n).map(|i| point(i, 0)).collect(),
            (0..=m).map(|j| point(n, j)).collect(),
            (0..=n).rev().map(|i| point(i, m)).collect(),
            (0..=m).rev().map(|j| point(0, j)).collect(),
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
        panel.close(name)
    }

    pub fn report(&self) -> Value {
        json!({
            "facets": self.plan.facets(),
            "cells": self.plan.cells,
            "smallest_cell_mm": tenth(self.smallest_cell),
            "largest_cell_mm": tenth(self.largest_cell),
            "deepest_fold_mm": tenth(self.deepest),
            "thickness_mm": tenth(self.thickness()),
            "volume_mm3": self.volume.round(),
        })
    }

    pub fn hints(&self) -> Value {
        json!({
            "cells": {"hint": format!("{} facets; cells from {:.0} to {:.0} mm", self.plan.facets(), self.smallest_cell, self.largest_cell)},
            "depth": {"hint": format!("Deepest fold {:.1} mm; {:.1} mm thick with the back", self.deepest, self.thickness())},
        })
    }
}

/// Rows of cells as close to square as the panel allows.
fn rows(size: Size, across: usize) -> usize {
    ((size.height * across as f64 / size.width).round() as usize).max(2)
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

/// `v` moved to the nearest whole number of steps from its place in the even lattice.
fn in_steps(v: f64, even: f64, step: f64) -> f64 {
    even + ((v - even) / step).round() * step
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

/// Every facet of a panel, as a class and cells in chains along the cells' diagonals. In a chain
/// each facet's last corner is the next one's first, and that is all they share. `odd` is 1 when the
/// panel's first cell has an odd place in the wall.
fn chain_cells([across, up]: [usize; 2], odd: usize) -> Vec<(usize, Vec<(usize, usize)>)> {
    let next = |(i, j): (usize, usize), step: isize| Some((i.checked_add_signed(step).filter(|&i| i < across)?, j + 1)).filter(|&(_, j)| j < up);
    let mut chains = Vec::new();
    for (n, class) in CLASSES.iter().enumerate() {
        for j in 0..up {
            for i in (0..across).filter(|i| (i + j + odd) % 2 == class.parity) {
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
    // A sketch, its chains, its end, its list of outlines and its faces; four sides and the back; the stitch, the folder and the sketches' group and hiding.
    sketch_sizes(chains).iter().map(|chains| chains + 4).sum::<usize>() + 5 * 4 + 4
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::tests::Recorder;

    fn single(params: Value) -> Result<Facets> {
        Plan::read(&params, Layout::single(&params)?)?.lattice()
    }

    fn wall(params: Value) -> Result<Facets> {
        Plan::read(&params, Layout::wall(&params)?)?.lattice()
    }

    #[test]
    fn the_rim_stays_where_it_is_and_the_lattice_never_folds() {
        for (x, y) in [(5, 5), (50, 50), (95, 5), (45, 42)] {
            for pull in [0, 60, 85] {
                for reach in [50, 700, 20_000] {
                    let f = single(json!({"centre_x": x, "centre_y": y, "pull": pull, "reach": reach})).unwrap();
                    for i in 0..=f.plan.cells[0] {
                        assert_eq!(f.point(i, 0)[1], 0.0);
                        assert_eq!(f.point(i, f.plan.cells[1])[1], 2400.0);
                        assert_eq!(f.point(i, 0)[2], 20.0);
                    }
                    // Facets that cover the panel once have the panel's area.
                    let area: f64 = f.sketches([0, 0]).iter().flatten().flatten().map(|t| plan_area(t).abs()).sum();
                    assert!((area - 1200.0 * 2400.0).abs() < 1.0, "{x} {y} {pull} {reach}: {area}");
                }
            }
        }
    }

    #[test]
    fn cells_are_smallest_near_the_centre() {
        let even = single(json!({"pull": 0})).unwrap();
        assert!((even.smallest_cell - 75.0).abs() < 1e-6 && (even.largest_cell - 75.0).abs() < 1e-6);
        let pulled = single(json!({"pull": 60})).unwrap();
        assert!(pulled.smallest_cell < 40.0 && pulled.largest_cell > 90.0);
    }

    #[test]
    fn neighbours_out_of_reach_share_a_plane_or_clearly_do_not() {
        for params in [
            json!({"cells": 9, "reach": 200}),
            json!({"cells": 12, "reach": 100, "pull": 20}),
            json!({"width": 60, "height": 90, "cells": 6, "reach": 10}),
        ] {
            let f = single(params).unwrap();
            let ([n, m], step) = (f.plan.cells, f.plan.step());
            let mut still = 0;
            for j in 0..=m {
                for i in 0..=n {
                    let p = f.point(i, j);
                    let even = [f.plan.layout.size.width * i as f64 / n as f64, f.plan.layout.size.height * j as f64 / m as f64];
                    for (v, even) in [(p[0], even[0]), (p[1], even[1])] {
                        let moved = (v - even).abs();
                        assert!(moved < 1e-6 || moved > step * 0.999, "{moved}");
                        still += usize::from(moved < 1e-6);
                    }
                }
            }
            assert!(still > (n + 1) * (m + 1) / 2);
        }
    }

    #[test]
    fn recesses_go_down_to_the_back_and_no_further() {
        let f = single(json!({"form": "recesses"})).unwrap();
        let low = f.points.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        let high = f.points.iter().map(|p| p[2]).fold(0.0, f64::max);
        assert!((low - 20.0).abs() < 1e-4 && (high - f.thickness()).abs() < 1e-4);
    }

    #[test]
    fn chains_hold_every_facet_once_and_share_only_corners() {
        let f = single(json!({"cells": 5, "height": 1700})).unwrap();
        let sketches = f.sketches([0, 0]);
        assert_eq!(sketches.iter().flatten().map(Vec::len).sum::<usize>(), f.plan.facets());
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
            let f = single(json!({"cells": cells, "height": height})).unwrap();
            let mut host = Recorder::default();
            f.build(&mut host).unwrap();
            assert_eq!(host.steps.len(), commands(f.plan.cells[0], f.plan.cells[1]));
            assert!(host.steps.len() <= MAX_COMMANDS);
        }
    }

    #[test]
    fn a_tower_too_tall_for_any_cells_is_refused() {
        assert!(matches!(single(json!({"width": 50, "height": 10_000})), Err(Error::Field("cells", _))));
    }

    #[test]
    fn too_many_cells_name_the_most_that_fit() {
        let Err(Error::Field("cells", message)) = single(json!({"cells": 40})) else { panic!("40 cells were taken") };
        let most: usize = message.split(' ').rev().nth(2).unwrap().parse().unwrap();
        assert!(single(json!({"cells": most})).is_ok());
        assert!(single(json!({"cells": most + 1})).is_err());
    }

    #[test]
    fn panels_of_a_wall_share_their_joint_and_never_fold() {
        for (x, y) in [(5, 5), (33, 50), (45, 42), (95, 95)] {
            for (pull, reach) in [(60, 700), (85, 300), (85, 20_000)] {
                // An odd number of cells, so neighbours start on cells of the other kind.
                let f = wall(json!({"cells": 7, "panels_up": 2, "centre_x": x, "centre_y": y, "pull": pull, "reach": reach})).unwrap();
                let panel = f.plan.layout.panel();
                let [n, m] = f.plan.cells;
                for j in 0..=2 * m {
                    assert!((f.point(n, j)[0] - panel.width).abs() < 1e-4);
                }
                for i in 0..=3 * n {
                    assert!((f.point(i, m)[1] - panel.height).abs() < 1e-4);
                }
                for column in 0..3 {
                    let area: f64 = f.sketches([column * n, m]).iter().flatten().flatten().map(|t| plan_area(t).abs()).sum();
                    assert!((area - panel.width * panel.height).abs() < 1.0, "{x} {y} {pull} {reach} {column}: {area}");
                }
            }
        }
    }
}
