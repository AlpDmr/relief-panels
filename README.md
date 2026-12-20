# Relief Panels

A [SolidCraft](https://github.com/tangency-labs/solidcraft) plugin that makes wall panels whose
pattern follows a point you place, one at a time or as a whole wall. Each panel is one closed solid.

| Faceted Wall | Fin Wall |
|---|---|
| ![Three panels of one faceted relief](docs/faceted-wall.png) | ![Three panels of wave fins](docs/fin-wall.png) |

## Install

Download `relief-panels.zip` from the [latest release](https://github.com/AlpDmr/relief-panels/releases/latest).
In SolidCraft, open the **Model** tab's **Plugins** menu, choose **Install plugin…** and pick the zip. SolidCraft offers later releases as updates.

## Commands

| Command | What it makes |
|---|---|
| **Faceted Relief** | A lattice of flat triangles, raised or recessed, whose cells crowd together around a centre. The rim stays straight. |
| **Wave Fins** | Upright fins on a solid back. Their front edges sway with rings that spread from one or two centres. |
| **Faceted Wall** | The faceted relief over a whole wall, divided into panels. |
| **Fin Wall** | The wave fins over a whole wall, divided into panels. |

A single panel lies flat, its back on Z 0 and its relief facing up. A wall stands on the ground with
its back at Y 0 and its relief facing the front. Its panels are equal, each a body of its own, with a
joint between them; the pattern runs on from panel to panel.

They are in the **Model** ribbon tab's **Plugins** group; when the group is full, open its menu and
choose **Relief Panels**. The form's **Preview** shows a single panel while you change
its values. A wall has no preview: it shows its progress while it is built, and you can cancel it.
The sketches a panel is built from are kept, hidden, in one Browser group per panel.

## Figures for the workshop

The form shows these under its fields as you type:

- **Faceted Relief:** the number of facets, the smallest and largest cell, the deepest fold and the
  overall thickness.
- **Wave Fins:** the thinnest place of a leaning fin, the narrowest gap between fins, the deepest fin
  and the overall thickness. The thinnest place is an estimate, to about a tenth of a millimetre.
- **Walls:** the number of panels and their size as well. For a large wall the form leaves out the
  figures that take long to work out; the reply has them all.

Programs that run the commands get the same figures in the reply, with the area and volume.

## Limits

- A panel has at most 40 fins. The most cells depend on the panel's proportions: 17 across on a
  1200 × 2400 mm panel. A value over the limit is refused, and the message names the most that fits.
- Fins never touch, even at full sway: the sway is a share of the free space between them.
- A wall has at most 24 panels, 12 across and 6 up.
- A default panel takes about 3 to 5 seconds to build, and so does its preview. A wall of three takes
  10 to 25 seconds, and one of 24 fin panels took about three minutes.

The plugin needs SolidCraft 0.67 or later. It reads and writes no files and has no network access.

## Build

You need Rust (through rustup) and [wasm-tools](https://github.com/bytecodealliance/wasm-tools).

```sh
cargo test
scripts/build.sh      # or scripts/build.ps1 on Windows
solidcraft-cli plugin check dist/relief-panels
solidcraft-cli plugin test dist/relief-panels --require-cases
```

Made from the [SolidCraft plugin template](https://github.com/AlpDmr/solidcraft-plugin-template).

## Licence

MIT or Apache-2.0, at your option.
