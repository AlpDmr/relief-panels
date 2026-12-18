# Relief Panels

A [SolidCraft](https://github.com/tangency-labs/solidcraft) plugin that makes wall panels whose
pattern follows a point you place. Each panel is one closed solid, lying flat with its back on
Z 0 and its relief facing up.

| Command | What it makes |
|---|---|
| **Faceted Relief** | A lattice of flat triangles, raised or recessed, whose cells crowd together around a centre. The rim stays straight. |
| **Wave Fins** | Upright fins on a solid back. Their front edges sway with rings that spread from one or two centres. |

Both are in the **Model** ribbon tab's **Plugins** group; when the group is full, open its menu and
choose **Relief Panels**. The form's **Preview** shows the panel while you change its values. The
sketches a panel is built from are kept, hidden, in one Browser group.

## Figures for the workshop

The form shows these under its fields as you type:

- **Faceted Relief:** the number of facets, the smallest and largest cell, the deepest fold and the
  overall thickness.
- **Wave Fins:** the thinnest place of a leaning fin, the narrowest gap between fins, the deepest fin
  and the overall thickness. The thinnest place is an estimate, to about a tenth of a millimetre.

Programs that run the commands get the same figures in the reply, with the panel's area and volume.

## Limits

- One run builds at most 40 fins. The most cells depend on the panel's proportions: 19 across on a
  1200 × 2400 mm panel. A value over the limit is refused, and the message names the most that fits.
- Fins never touch, even at full sway: the sway is a share of the free space between them.
- A default panel takes about 3 to 5 seconds to build, and so does its preview.

The plugin needs SolidCraft 0.66 or later. It reads and writes no files and has no network access.

## Build

You need Rust (through rustup) and [wasm-tools](https://github.com/bytecodealliance/wasm-tools).

```sh
cargo test
scripts/build.sh      # or scripts/build.ps1 on Windows
solidcraft-cli plugin check dist/relief-panels
solidcraft-cli plugin test dist/relief-panels --require-cases
```

## Licence

MIT or Apache-2.0, at your option.
