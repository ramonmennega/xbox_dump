# Xbox Dump Asset Viewer (Rust)

A Windows desktop prototype for inspecting and rendering **individual supported assets** from an extracted Xbox game-dump folder. The application scans the selected directory, builds a preview catalog, and lets you cycle through individual OBJ/GLTF/GLB models and ordinary raster images. Models are loaded on demand, normalized to a common inspection size, and rendered with wgpu on the PC GPU.

> This is not a RAGE Engine emulator. Of the proprietary containers it decodes only the textures in `.ttpf` (RDS5) stores, using the layout documented in `readme1.md`. RPF, XVD, DDS, models and other RAGE-specific assets still need format research and decoders before their contents can be rendered.

## Requirements

- Windows 10/11
- Rust stable with Cargo (edition 2024): https://rustup.rs/
- A graphics driver supporting Direct3D 12
- Visual Studio C++ Build Tools if required by native dependencies

## Build

```powershell
cargo check
cargo build --release
```

## Run

Scan the dump folder and open the asset viewer:

```powershell
cargo run --release -- --dump "F:\xbox_dump\dump_files"
```

Open a particular supported model first:

```powershell
cargo run --release -- --dump "F:\xbox_dump\dump_files" --model "F:\models\sample.glb"
```

You can also set `XBOX_DUMP_DIR` and run without `--dump`:

```powershell
$env:XBOX_DUMP_DIR = "F:\xbox_dump\dump_files"
cargo run --release
```

Open one texture store directly (no folder scan), optionally starting at a record:

```powershell
cargo run --release -- --ttpf "F:\xbox_dump\dump_files\data\ttdb\graphics\ttdb_graphics.ttpf" --record 683
```

Or use the included batch file (it also accepts a `.ttpf` file instead of a folder):

```powershell
run_viewer.bat "F:\xbox_dump\dump_files"
run_viewer.bat "F:\xbox_dump\dump_files" "F:\models\sample.glb"
run_viewer.bat "F:\xbox_dump\dump_files\data\ttdb\ui\ttdb_ui.ttpf"
```

## Controls

- Right Arrow / Space: next catalog asset
- Left Arrow: previous catalog asset
- Down / Up Arrow: next / previous texture inside the selected `.ttpf`
- Page Down / Page Up: 50 textures forward / back inside the `.ttpf`
- Hold left mouse button and drag: orbit the 3D view
- Mouse wheel: zoom
- Xbox controller D-pad right / A: next asset
- Xbox controller D-pad left / B: previous asset
- Xbox controller D-pad down / up: next / previous texture in the `.ttpf`; RB / LB: 50 forward / back
- Xbox controller left stick: orbit
- Xbox controller right stick Y: zoom
- Escape / controller Select: close

The catalog prioritizes supported 3D models, followed by raster images. The title bar shows the selected filename, asset type and catalog position. Model files are loaded when selected rather than all being kept in memory at once.

## Currently rendered assets

| Format | Current behavior |
|---|---|
| OBJ | Loads mesh geometry and renders it; external MTL/material textures are not yet reconstructed |
| GLTF / GLB | Loads mesh geometry and the first embedded/imported image when available |
| PNG, JPEG, BMP, GIF, WebP, TIFF, TGA, ICO | Displays the image on the viewer's preview cube |
| TTPF (RDS5 texture store) | Decodes mip 0 of each texture (Gfx10 detiling, BCPack, BC1/3/4/5/7, RGBA8, BGRA8, R8/A8, RGBA16F/R16F) and shows it on a flat panel; the title bar shows record, format, size, mode and name hash. Records the layout model does not cover are skipped and counted in the console. Textures above 8192 px are halved for display |

Imported model geometry is centered and scaled to fit the inspection camera. This is a basic geometry/texture preview, not a reconstruction of the original game's materials or lighting.

## Scanning and identification

- Recursively enumerates files using an iterative directory walk.
- Does not follow symlinks.
- Reads basic file metadata and a short header; it does not load the entire dump into RAM.
- Identifies PE executables and DLLs and runs the existing PE import/section inspection.
- Classifies common image, model, DDS, RAGE and Xbox container extensions.
- Builds a bounded preview catalog: up to 512 OBJ/GLTF/GLB models and 128 raster images.
- Loads selected images/models on demand.
- Skips raster images larger than 64 megapixels.

The 224 GB dump is not read into RAM as a single operation. The scan still enumerates all files and reads a small header from each file, so a very large or slow drive may take time.

## Known limitations / next milestones

1. No graphical thumbnail/file-browser panel yet; use the arrow keys to navigate the supported preview catalog.
2. DDS is identified but not decoded in this build.
3. RPF/XVD and RAGE-specific assets are identified, not unpacked or interpreted. In `.ttpf` stores only textures are decoded, and only mip 0 of slice 0; BC2, BC6H and BCPack codecs 2 and 6 are not decoded.
4. OBJ MTL material files and their texture maps are not yet reconstructed.
5. GLTF node transforms, skinning, animation and full PBR material properties are not reconstructed by this basic loader.
6. Original RAGE shaders, skeletons, streaming and lighting are not reconstructed.
7. Proprietary format support must be developed from verified file samples and format analysis; extension names alone are not sufficient.

## Technology

Rust, winit 0.30, wgpu 24 (Direct3D 12 backend), glam, image, gltf, tobj, bytemuck, pollster and gilrs.
