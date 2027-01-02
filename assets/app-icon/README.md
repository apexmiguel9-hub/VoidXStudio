# FigCraft app icon

A **chameleon**: an engraving portrait in profile with a curled tail, in the Crafting Apps'
owl-template framing (full-bleed field, head and body filling the tile, body running off the edges).

## Palette

Exactly three colours:

| Colour | Hex | Used for |
|---|---|---|
| Ink | `#0b0b0c` | line work and contours |
| Paper | `#efe9dc` | the figure |
| FigCraft green (app colour) | `#02da96` | the full-bleed field |

## Geometry

A 512-unit tile (`viewBox="0 0 512 512"`), rounded square with `rx=112`, no border. The macOS
renders pad it onto Apple's 824/1024 icon grid; Windows and Linux use the tile edge to edge, with
its rounded corners, like the other Crafting Apps.

## Provenance

The owner's original engraving-style drawing (1500 px, keyed to the palette), supplied for
FigCraft and vectorised. The source
image is not kept in this repo. License: see `LICENSE.txt`.

## Files

- `figcraft.svg`: canonical master (traced at 1500 px, the source's size).
- `figcraft-small.svg`: lighter trace (traced at 1024 px); also the hicolor scalable icon.
- `figcraft-<size>.png` (16–1024): renders on the macOS grid; `packaging/macos/package.sh` builds
  the `.icns` from them.
- `figcraft.ico`: Windows icon, 16–256 px, embedded in the `.exe` by `apps/figcraft/build.rs`.
- `hicolor/<size>/apps/ai.storyteller.figcraft.png` (16–512) and `hicolor/scalable/...svg`:
  Linux icon theme; the 256 px one is also the runtime window icon off macOS.

## Regenerate

Replace `figcraft.svg` (and `figcraft-small.svg`), then run `cargo xtask icon`. It needs `resvg`
(`cargo install resvg`).

## The VoidXStudio icon

The VoidXStudio app's own icon, drawn by hand by the owner in the app:

- `voidxstudio.png` (500×500): the full icon — the rounded square, the VX logo and the
  "VoidXStudio" wordmark. The app UI (Home and About) paints it as-is (`theme::paint_app_icon`).
- `voidxstudio.svg`: the vector source of the same drawing.
- `voidxstudio-source.xml`: the drawing as an Android `<vector>` drawable (six paths). The Android
  launcher's adaptive foreground (`res/drawable/ic_launcher_foreground.xml`) takes only the VX
  logo's two paths (paths 2 and 3), with their shapes and linear gradients unmodified, centred in
  the adaptive safe zone; the rounded square and the wordmark are left out of the launcher, as the
  owner asked.

Provenance: the owner's original files, copied into this repository unmodified (the originals stay
where they were); nothing was redesigned. Licence: MIT OR Apache-2.0, as original work of the
project (the same terms as the rest of the repository; `LICENSE-MIT`, `LICENSE-APACHE`).
