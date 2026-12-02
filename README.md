# Xbox Game Asset Research & Reconstruction

> Reverse engineering the game's asset container, extracting resources, identifying texture formats, and ultimately reconstructing the original game assets and main menu.

**Project status:** Active research
**Current phase:** Resource analysis and texture identification
**Repository:** [ramonmennega/xbox_dump](https://github.com/ramonmennega/xbox_dump)

---

## 1. Project objectives

The objective is to understand and reconstruct the game's original asset pipeline, starting with its proprietary container formats.

The project aims to achieve the following:

1. Understand the RDS5 container format.
2. Understand the ETPF resource metadata format.
3. Extract all referenced resources without corruption.
4. Identify texture formats, dimensions, and memory layouts.
5. Decode and preview the original textures correctly.
6. Identify and extract other asset types, including models, materials, shaders, audio, and UI resources.
7. Reconstruct the relationships between resources.
8. Rebuild the game's original visual assets.
9. Reconstruct the original main menu as accurately as possible.

The long-term objective is not simply to extract individual files. It is to understand how the original game stores, references, and renders its assets.

---

# 2. Current technical environment

The project currently uses:

| Component    | Purpose                                                    |
| ------------ | ---------------------------------------------------------- |
| Rust         | Main reverse-engineering and extraction implementation     |
| Python       | Binary inspection, analysis, texture decoding and previews |
| Pillow       | Image processing and PNG generation                        |
| PowerShell   | Windows development and execution environment              |
| RDS5         | Container format being investigated                        |
| ETPF         | Resource metadata format being investigated                |
| BCPack       | One of the compression formats encountered                 |
| Zlib         | Compression format encountered in RDS5 chunks              |
| Git / GitHub | Source control and research documentation                  |

### Main project files

Known source files and tools include:

- `src/rds5.rs`
- `src/bcpack.rs`
- `src/bin/resource_dump_probe.rs`

The project also produces several research and extraction directories:

- `resource_dumps/`
- `texture_candidates/`
- `texture_previews/`
- `ttpf_reports/`

The exact current repository directory structure should be verified against the GitHub repository.

---

# 3. Completed research

## Milestone 1 — RDS5 container analysis

\<details>
\<summary>\<strong>Status: Completed — initial format understanding\</strong>\</summary>

The investigated file:

`ttdb_graphics.ttpf`

The file uses an RDS5 container structure.

### Confirmed header information

| Property             |             Value |
| -------------------- | ----------------: |
| Magic                |            `RDS5` |
| Header size          |            `0x10` |
| Boundary entry size  |           8 bytes |
| Entry/boundary count |              1550 |
| Total chunks         |              1549 |
| Payload chunks       |              1548 |
| ETPF metadata offset |  12544 (`0x3100`) |
| Virtual size         | 125,677,568 bytes |
| Physical file size   |  34,411,776 bytes |

### Boundary decoding

The current implementation interprets each 64-bit boundary entry as follows:

```rust
physical = (raw & 0x03FF_FFFF) * 256;

codec = ((raw >> 26) & 0x0F) as u8;

virtual_offset =
    ((raw >> 30) & 0x003F_FFFF) * 4096;

padding = (raw >> 52) as u16;
```

### Chunk handling

The first chunk contains the ETPF metadata rather than ordinary resource payload.

The first payload chunk therefore maps to total chunk index 1.

The implementation uses:

```rust
file.chunk(chunk_index + 1);

file.read_payload_chunk(chunk_index);
```

### Compression distribution

The investigated container contains:

| Codec     | Chunk count |
| --------- | ----------: |
| Codec 0   |           1 |
| Codec 1   |          18 |
| Codec 3   |           1 |
| Codec 5   |         100 |
| Codec 7   |          27 |
| Codec 8   |        1402 |
| **Total** |    **1549** |

The container therefore contains multiple compression types.

**Important:** Not all compression formats have been fully identified or independently validated. Codec 8 is encountered frequently, while BCPack-related decoding still requires further verification.

\</details>

## Milestone 2 — ETPF metadata analysis

\<details> \<summary>\<strong>Status: Completed — initial metadata mapping\</strong>\</summary>

The metadata begins at physical offset:

`0x3100`

Its magic is:

```text
ETPF
```

### Header

| Offset | Value            | Current interpretation       |
| ------ | ---------------- | ---------------------------- |
| `0x00` | ETPF             | Magic                        |
| `0x08` | 912              | Record count                 |
| `0x0C` | 17040 (`0x4290`) | Unknown section/offset field |

### Record structure

The current interpretation uses 16-byte records:

```text
Descriptor A : u32
Descriptor B : u32
ID           : u32
TAIL         : u32
```

There are 912 records.

### Resource-to-chunk mapping

An important discovery:

```text
ID & 0xFFFF = page index

virtual_offset = page_index * 4096
```

All 912 tested records mapped to the expected RDS5 payload chunk virtual offsets.

**Result:**

```text
Records tested: 912
Mapping mismatches: 0
```

The exact semantics of Descriptor A, Descriptor B, and TAIL remain unknown.

\</details>

## Milestone 3 — Resource extraction

\<details>
\<summary>\<strong>Status: Completed — 912 resources exported\</strong>\</summary>

A Rust extraction probe was created:

`src/bin/resource_dump_probe.rs`

The tool exports decoded payload chunks referenced by the ETPF records.

### Results

```text
Exported:    912
Mismatches:  0
Output:      resource_dumps
```

The export includes:

- Individual binary resource files.
- Resource IDs.
- Descriptor A and B values.
- Record indices.
- Codec information.
- Virtual offsets.
- Resource sizes.
- Local offsets.

A CSV index is generated:

`resource_dumps/resource_index.csv`

Example filename:

```text
resource_081_000004D7.bin
```

**Important:** These are decoded resource payloads. They are not necessarily complete, standalone image or model files.

\</details>

## Milestone 4 — Resource classification

\<details>
\<summary>\<strong>Status: In progress — initial binary analysis completed\</strong>\</summary>

Several resources have been inspected for:

- File size.
- Non-zero byte count.
- First non-zero offset.
- Unique byte values.
- Repeated byte sequences.
- Descriptor patterns.
- Similarities between resources.

### Selected resources

| Entry | Resource ID |    Size | Descriptor A | Descriptor B |
| ----- | ----------- | ------: | ------------ | ------------ |
| 7     | `10600015`  |  12 KiB | `50FFC07F`   | `03200313`   |
| 15    | `0000004B`  |   4 KiB | `700FC03F`   | `01200238`   |
| 17    | `2100004D`  |  32 KiB | `900FC1FF`   | `02200311`   |
| 43    | `20E00086`  |  28 KiB | `907FC03F`   | `02200239`   |
| 78    | `000000D5`  |  64 KiB | `803FC0FF`   | `00A07E99`   |
| 81    | `000004D7`  | 512 KiB | `00FFC3FF`   | `00200281`   |
| 96    | `0000059A`  | 512 KiB | `00FFC3FF`   | `00200281`   |
| 109   | `0000062E`  | 512 KiB | `00FFC3FF`   | `00200281`   |

### Interesting discovery

Entries 81, 96, and 109 share:

- Identical resource sizes.
- Identical Descriptor A values.
- Identical Descriptor B values.
- Identical first 32 bytes.
- Different contents beyond their shared initial data.

This suggests that these resources may belong to the same resource type or follow the same storage layout.

The actual meaning of their descriptors has not yet been established.

\</details>

---

# 4. Texture format investigation

## Milestone 5 — Initial texture decoding

\<details>
\<summary>\<strong>Status: In progress — promising BC4 results\</strong>\</summary>

Several resources were tested against possible texture formats, including:

- R8G8B8A8_UNORM
- BC1_UNORM
- BC4_UNORM
- BC5_UNORM
- BC7_UNORM

These are currently candidate interpretations, not a fully validated classification.

### Entries 81, 96 and 109

All three resources are exactly:

```text
524288 bytes
```

This size matches a 1024×1024 BC4 texture:

```text
1024 × 1024 / 16 × 8 = 524288 bytes
```

BC4 stores one compressed channel using 8 bytes per 4×4 block.

A Python BC4 decoder was implemented and used to produce:

```text
texture_previews/
├── resource_081_000004D7_bc4.png
├── resource_096_0000059A_bc4.png
└── resource_109_0000062E_bc4.png
```

### Observed result

All three decoded images are grayscale textures.

They are visually different from one another.

This makes BC4_UNORM a strong candidate, but it is not yet confirmed against the original Xbox texture format and memory layout.

### Texture statistics

| Property      |  Entry 81 |  Entry 96 | Entry 109 |
| ------------- | --------: | --------: | --------: |
| Dimensions    | 1024×1024 | 1024×1024 | 1024×1024 |
| Minimum       |         0 |         0 |         0 |
| Maximum       |       255 |       255 |       166 |
| Mean          |     42.44 |     21.09 |     20.01 |
| Median        |         0 |         0 |         0 |
| Unique values |       256 |       255 |       167 |
| Black pixels  |    70.71% |    79.45% |    78.56% |

### Repeated block discovery

The first 8 bytes of these resources are:

```text
FF 00 49 92 24 49 92 24
```

This exact block appears repeatedly throughout the resources.

For Entry 81, several large regions consist entirely of this repeated block.

Under the current BC4 interpretation, this represents a repeated grayscale block pattern.

The repeated regions also align with 4×4 texture block rows under the 1024×1024 assumption.

This is useful evidence for a block-compressed texture interpretation.

### Unknown texture semantics

Possible uses include:

- Material masks.
- Ambient occlusion.
- Height maps.
- Roughness maps.
- Other single-channel material data.

The actual semantic purpose is unknown.

\</details>

---

## Milestone 6 — Texture format and layout (2 December 2026 update)

**Status: Largely done for `ttdb_graphics.ttpf`. Evidence levels are given per finding.**

Tools: `tools/ttpf.py`, `tools/export_spans.py`, `tools/gfx10.py`, `tools/bcdecode.py`, `tools/preview_spans.py` (Python, read-only on the dump).

### ETPF record layout — strong candidate

The four u32 values per record decode as follows (same layout as `src/etpf.rs`):

```text
A: width-1 (14 bits) | height-1 (14 bits) | packed_mips (4 bits)
B: non_tail_mips (3) | DXGI format (7) | depth_or_slices-1 (11) | dimension (2) | mode (9)
C: page (21 bits) | stream_meta (11 bits)        virtual_base = page * 4096
D: tail, zero for 907 of 912 records
```

The ETPF header also holds a version at `0x04` (634). The page index is 21 bits, not 16: `ID & 0xFFFF` only works on small containers.

Support: with this layout every one of the 912 spans is at least as large as its full mip chain, and a Gfx10 size model reproduces 909 of 912 span sizes to the byte.

### Resources span several chunks — confirmed

A resource runs from its `virtual_base` to the next greater `virtual_base`. The 912 spans cover all 125,628,416 mapped bytes of the 1,548 payload chunks. The earlier `resource_dumps/` export held only the first chunk of each resource; `resource_spans/` holds the full spans.

20 spans contain BCPack chunks that the Python tools cannot decode (zero-filled, flagged in `span_index.csv`). The codec number matches the format in every case: codec 1 on BC1, 3 on BC3, 5 on BC5, 7 on BC7.

### Formats in this container

| Format | Records |
| --- | ---: |
| RGBA8 | 765 |
| BC1 / BC1 sRGB | 46 / 10 |
| BC4 | 41 |
| BC7 / BC7 sRGB | 23 / 8 |
| BGRA8 | 9 |
| BC5 | 4 |
| RGBA16F | 3 |
| BC3 | 2 |
| R16F | 1 |

### BC4 — confirmed

Entries 81, 96 and 109 are 1024x1024 BC4 by descriptor, by size, and by picture: after detiling they are font atlases. The earlier grayscale previews were the right format read in the wrong order (the data is swizzled).

### Memory layout — strong candidate

The data is tiled in the Gfx10 standard-swizzle style:

- Mode 0 and 1 use 64 KiB blocks; modes 2, 4, 6 and 18 use 4 KiB blocks.
- The mip chain is stored in reverse: the mip-tail block first, mip 0 last.
- Arrays (mode 1) store all tail blocks first, then the mip 0 planes.
- Bit patterns per element size are in `tools/gfx10.py`. The 64 KiB patterns and the 4-byte 4 KiB pattern were recovered by a smoothness search; the 8- and 16-byte 4 KiB patterns were checked by clean decodes (records 43 and 7).

None of this has been checked against AMD's addrlib source yet.

### Preview results (`span_previews/preview_index.csv`)

| Status | Records |
| --- | ---: |
| Previewed, layout verified by size model | 118 |
| Previewed but not pictures (small uncompressed mode-2 records) | 771 |
| Skipped: undecoded BCPack chunks | 20 |
| Skipped: size model mismatch (records 86, 177, 901) | 3 |

About 35 of the 118 were inspected by eye and all were clean. The 771 small mode-2 RGBA8/BGRA8/float records decode to horizontal streaks that stop part-way down, so they are probably data rather than pictures, or use another layout: **unknown**.

### Second container: `ttdb_ui.ttpf` (845 MB, 10,013 records)

The same tools ran unchanged on the UI container.

| Check | Result |
| --- | --- |
| ETPF version | 634 |
| Spans exported (`resource_spans_ui/`) | 10,013, covering all 1,390,243,840 mapped bytes |
| Size model matches span size | 9,997 of 9,997 records with a known format |
| Complete (zlib/raw only) | 6,547 |
| Need BCPack | 3,466 (2,685 BC1 on codec 1, 738 BC7 on codec 7, 43 BC4 on codec 4) |
| Previews written (`span_previews_ui/`) | 6,534, plus 9 unverified uncompressed mode-2 |
| No swizzle table | 4 (1-byte A8 in 64 KiB blocks) |

Formats: BC1 3,801, BC7 3,383, BC7 sRGB 1,828, BC3 928, BC4 57, A8 (DXGI 65) 16. Modes: 0, 2 and 4 only; no arrays.

A random sample of 36 previews across the 12 largest size/format groups was inspected by eye and all 36 were clean (icons, portraits, vehicle shots, in-game web pages, cards). This raises the layout from "fits one file" to "fits two files": still **strong candidate** until checked against addrlib.

Codec 4 on BC4 is new here, so the rule "BCPack codec number = BCn format" now holds for 1, 3, 4, 5 and 7.

The records have no names in what has been decoded so far, so main-menu assets cannot yet be picked out except by looking.

### BCPack decoding and cross-check against `bcpack-rs` (2 December, later)

`tools/ttpf.py` now sends BCPack chunks (codecs 1, 3, 4, 5, 7) to the `bcpack` command-line tool from [bcpack-rs](https://github.com/Ahmet-Dedeler/bcpack-rs), the crate already listed in `Cargo.toml`. Build it once and point the tools at it:

```powershell
cargo install --git https://github.com/Ahmet-Dedeler/bcpack-rs
$env:BCPACK_BIN = "$env:USERPROFILE\.cargo\bin\bcpack.exe"
python tools\export_spans.py F:\xbox_dump\dump_files\data\ttdb\ui\ttdb_ui.ttpf resource_spans_ui
python tools\preview_spans.py resource_spans_ui span_previews_ui
```

Results with BCPack enabled:

| Container | Spans complete | Previews |
| --- | ---: | ---: |
| `ttdb_graphics.ttpf` | 912 of 912 | 137 verified, 771 unverified mode-2 uncompressed, 4 skipped |
| `ttdb_ui.ttpf` | 10,013 of 10,013 | 10,000 verified, 9 unverified mode-2 uncompressed, 4 skipped (A8) |

**Swizzle patterns — confirmed.** The four BC patterns in `tools/gfx10.py` (8- and 16-byte elements, 4 KiB and 64 KiB) are bit-for-bit the same as the ones in `bcpack-rs` (`src/ttpf.rs`), which were found independently. The 4-byte patterns have no outside reference and stay a strong candidate.

**Pixel comparison with `bcpack ttpf-export`.** On a sample of 78 textures from both containers, every mode-0 and mode-4 texture matched: identical for BC3/BC4/BC7, at most 1 level apart for BC1 (two BC1 decoders rounding differently). For mode-2 textures in `ttdb_ui` the two disagree, and by eye ours is the correct one (clean icons and photos; the reference output is shrunken with garbage below). The difference is the mip count: we use `packed_mips + non_tail_mips`, the reference uses `packed_mips + 1`.

**BC1 through BCPack is a reconstruction, not a bit-exact copy.** `bcpack-rs` documents its BC1 tables as fitted (about 35 dB against the plain mips). BC3/BC4/BC5/BC7 are documented as byte-identical to a reference decoder. 35 BCPack previews (BC1, BC4, BC7) were inspected by eye and all were clean.

**Name hashes — confirmed.** Directly after the 16-byte descriptors the ETPF block holds one u64 per record, unique and sorted ascending (they use all 64 bits; an earlier note about a zero top byte was wrong). They are exported as `name_hash` in `span_index.csv`.

The hash is the first 64 bits of **MurmurHash3_x64_128, seed 0, over the lowercase texture name** with no path and no extension. Evidence: 173 guessed names hit a 64-bit value in the tables (chance hits are effectively impossible), and the pictures match the names (`lock` is a padlock, `icon_exit` an exit arrow, `logo_bink` the Bink logo, `overpassmedium` a font atlas).

- `tools/name_hashes.py` hashes names, tests candidate lists (`crack`) and writes `names.csv` next to each `span_index.csv` (`apply`).
- `names/known_names.txt` holds the names found so far (first pass: 173; see the word-list run below for current counts).
- UI names follow `<category>_<name>[_<state>]`. Categories seen: audio, contact, filter, heat, icon, inventory, logo, map, menu, mod, notification, payment, social, stat, sticker, trophy, vehicle, weapon. Normal maps elsewhere end in `_n` or `_nm`.
- Across all 57 `.ttpf` stores there are 357,067 distinct hashes.

What did not work: ten other 64-bit hashes (FNV-1/1a, Murmur64A, xxHash64, three CRC-64s, djb2, sdbm, 64-bit one-at-a-time); strings from the executable as names (only `test`, `temp` and `overpassmedium` hit); looking for hashes next to strings in the executable (91 hashes are hard-coded there, all as bare constants); the `.rpf` archives (no readable strings, no raw hashes).

Coverage is now limited only by the word list: names have to be guessed.

**Word-list run (2 December, later).** `tools/namecrack/` is a small Rust program that hashes every combination of up to three word lists (about 25 million names per second on two cores). Lists used: a hand-written UI vocabulary, tokens from the executable's strings, [dwyl/english-words](https://github.com/dwyl/english-words) `words_alpha.txt`, [google-10000-english](https://github.com/first20hours/google-10000-english), and object, vehicle, weapon, ped and string lists from [DurtyFree/gta-v-data-dumps](https://github.com/DurtyFree/gta-v-data-dumps). The lists themselves are not in this repository.

```powershell
cargo build --release --manifest-path tools\namecrack\Cargo.toml
# targets.bin = all name hashes as little-endian u64; lists are one word per line
tools\namecrack\target\release\namecrack targets.bin _ cats.txt words_alpha.txt states.txt >> hits.txt
python tools\name_hashes.py crack hits.txt
python tools\name_hashes.py apply
```

| Store | Named | Of |
| --- | ---: | ---: |
| `ttdb_ui` | 479 | 10,013 |
| `ttdb_graphics` | 24 | 912 |
| all other stores together | 174 | about 346,000 |

Where the UI names landed: small icons are well covered (161 of 974 128x128 BC7, 135 of 390 64x64 BC3). The four biggest families are almost untouched: 2,706 BC1 512x512, 1,828 BC7 sRGB 256x256, 1,105 BC7 512x256 and 578 BC1 512x1024 have 6 names between them, so their naming scheme is still unknown. Numbered names (`word_word_000`) and GTA V vehicle, weapon and ped names added almost nothing.

The named UI textures are in-game phone and HUD assets (apps, contacts, map filters, payment, vehicle controls). No name containing `frontend`, `pause`, `landing`, `title` or `loading` has hit, so either the main menu uses differently named textures or its assets live outside `ttdb_ui` (for example in the `.rpf` archives or `movies.rpf`). `credits_vi_logo` is the only logo-type name found.

### Main-menu candidates in `ttdb_ui` (by eye, 2 December)

All 455 landscape or square textures of 1024 px and up were laid out as contact sheets in `span_previews_ui/menu_candidates/` and looked through.

What they are, by eye: the 343 at 1024x512 are almost all mission or chapter still images and in-game computer, phone and web screens. The larger ones are mostly arcade mini-game art, ATM screens and an in-game console dashboard. None of that is the main menu.

Shortlist (`shortlist.png`), **hypothesis** only:

- Logos: #1428 (full colour game logo), #7423 `credits_vi_logo`, #6881 (outline "VI" on dark), #7360 (dark emblem, unidentified).
- A set of 17 flat one-colour silhouette illustrations at 2048x1024 with transparency (palms, skyline, yacht, sea plane, sports car, flamingos, parasols, cocktail, pistol, fence, pool ladder): #272, #575, #809, #1679, #1831, #2234, #3125, #3301, #3302, #3993, #4377, #4684, #5018, #5961, #6590, #7602, #8326. Same style, so they are one set of backdrop art; where the game uses them is not established.
- #602 (palm corner) and #8214 (road map lines), 1024x1024.

Not yet looked at: the 827 portrait textures (512x1024 and taller) and everything below 1024 px.

### The main menu is video: `movies.rpf` (2 December)

Description of the real menu (from the owner): an animation or series of animations that opens on six stars over a grey background, runs through the animations and ends on a menu with a grey background and two Xbox button prompts.

That matches video, not textures, and the videos are readable:

- **Confirmed:** `movies.rpf` (8.2 GiB) stores its contents as plain Bink 2 files (`KB2n`, a few `KB2j`), each starting on a 4096-byte boundary. No decompression or decryption is involved. A scan finds **515 videos, 8.22 GiB, 3.94 hours**, which is the whole archive.
- `tools/carve_bink.py` lists them (`movies_index.csv`: offset, size, resolution, frames, fps, seconds) and copies selected ones out as `.bk2`.
- Resolutions: 246 at 1280x720, 130 at 1920x1080, 67 at 720x1280 (portrait), 23 at 512x512, 19 at 1024x1024, 14 at 2560x1440, plus a few wide strips.
- The 14 videos at 2560x1440 (the highest resolution, 4 to 73 seconds, indexes 0, 1, 2, 5, 6, 11, 12, 13, 14, 17, 18, 19, 22, 23) are copied to `movies_out/` as the first guess for the intro sequence. **Hypothesis:** nothing in the data marks them as the intro.
- The videos have not been watched. The ffmpeg available here decodes Bink 1 only, so Bink 2 playback needs a Bink player on Windows (RAD Video Tools).
- The archive has no readable file names, so which video is which is unknown.
- Owner's check (2 December): the 14 videos at 2560x1440 were watched with the Bink player and **none of them is the menu**. The 2560x1440 hypothesis is rejected.
- Next batches copied out: all 130 videos at 1920x1080 (`movies_out/1920x1080/`, 6.9 GiB) and the 58 videos of unusual sizes (`movies_out/other_sizes/`, 263 MiB), which include the only 3840x2160 video (index 177, 15 s). Still in the archive only: 246 at 1280x720 and 67 at 720x1280.
- Suggested viewing order (**hypothesis**, from clip lengths only): index 177 first; then the runs of short 1920x1080 clips that sit together in the archive and have identical frame counts, which is what a series of short animations would look like: 7 to 10 (four clips of 85 frames), 15 and 16, and 42 to 48 (1 s, five clips of 70 frames, 1 s).
- **Confirmed by the owner (2 December): video index 177 is the main-menu intro movie.** It is the only 3840x2160 video in the archive: 450 frames at 30 fps (15.0 s), 81 MiB (84,828,076 bytes), Bink 2 revision `n`, one audio track at 48 kHz, at offset 1,067,171,840 in `movies.rpf`. A copy is kept as `movies_out/menu/menu_intro_movie_177.bk2`. The viewing-order guess put it first; the guesses about the short 1920x1080 runs are untested.
- Its neighbours in the archive, 178 to 182, are 1920x1080 clips of 30 s, 15 s, 15.6 s, 15 s and 30 s. Two of them have the same 450 frames as the intro, so they may be related menu clips: **hypothesis**, not watched.
- Owner's answer (2 December): video 177 contains the six stars and the animations but **stops before the menu appears**. So the grey menu with the two button prompts is a separate asset: another video, or UI drawn by the game. Which one is open.
- Owner's check (2 December): videos 178 to 182 were watched and are **not menu related**. The neighbour hypothesis is rejected.
- Lead for the two button prompts (2 December, **hypothesis**): all 137 verified previews of `ttdb_graphics` were looked through. It holds the font atlases plus a set of plain BC4 shape masks: circles (#360, #444 soft-edged, #683) and rounded pills (#297, #638, #840 soft-edged). Those are the kind of shapes a game draws button prompts from, with a letter from a font on top. Font atlas #152 contains a star glyph and doubled letters (X X, Y Y, A A), and atlases #321 and #513 contain arrow glyphs. No ready-made Xbox button icons were found in `ttdb_graphics`, `ttdb_ui` or `platform.ttpf`. Collected in `span_previews/menu_candidates/prompt_parts.png`.
- Owner's description of the final screen (2 December): the game appears to draw the prompts itself. Bottom right: a Y prompt that the owner believes is the account picker, and a second prompt showing the player name (default "Player"). This is from memory, not a screenshot.
- `menu_rebuild/index.html` (draft 1): a browser page that plays the converted intro (`movies_out/menu/menu_intro_movie_177.mp4`, once it exists) and then fades to a grey screen with the two prompts bottom right. Only the circle shape comes from the game (`ttdb_graphics` record 683). The grey value, the label wording, the second button's letter, the font, sizes and positions are **guesses** to be corrected against the real screen. `?player=Name` in the address sets the player name.
- **Reference screenshot of the real menu screen (2 December, from the owner):** saved as `menu_rebuild/reference_menu_screenshot.png` (640x351). Measured from it: flat background rgb(32, 32, 44), so dark blue-grey rather than mid grey; three prompts in one row bottom right, not two: `ACCOUNT PICKER (Y)`, `SCREEN NARRATION (OFF) (X)`, `PLAYER (A)`; each is a white label in a bold condensed uppercase font followed by a white circle with a dark letter; the row ends about 3.3% from the right edge and sits about 3% above the bottom. Nothing else is on the screen. The earlier description from memory (two prompts) is superseded.
- `menu_rebuild/index.html` is now **draft 2**, matched to that screenshot: background colour, the three prompts, their order, label-then-button layout and margins. X toggles the narration label between Off and On. Still stand-ins: the font (Bahnschrift condensed on Windows instead of the game font) and exact sizes. The circle is the game's own shape (record 683).
- Next for the menu: identify which font atlas in `ttdb_graphics` is the prompt font and cut its glyphs, so the labels use the game's own letters.
- Own Bink 2 to MP4 converter (2 December): not achieved. The only open decoder found, NihAV, is documented by its author as handling Bink 2 revisions `f` to `j`, and its demuxer accepts up to `k`; these files are revision `n`. Its source was downloaded into the sandbox, but building a patched copy was not possible there, and there is no public description of revision `n` to write a decoder from. Conversion therefore goes through RAD Video Tools ("Convert a file") on the owner's PC.
- Playback check (2 December): stock FFmpeg and VLC do not decode Bink 2 video (FFmpeg reports "Bink 2 video is not implemented"); only unmerged patches for older revisions exist, and these files are revision `n`. So the videos have to be watched with the official Bink player on Windows, installed by the owner. Until that is done, identifying the intro clips is blocked.

Also checked:

- `platform.ttpf` holds a single 1024x512 texture: an illustration of an Xbox controller. No button glyphs.
- A targeted name search for star, wanted-level and controller-button texture names (about 100 words in two- and three-word combinations, with and without the UI vocabulary) found no new names.

### RPF9 archives are readable without their table of contents (2 December)

**Working rule from the owner:** nothing about how the menu looks may be guessed. Layout, text, fonts and colours have to be read from the game files. `menu_rebuild/` drafts 1 and 2 were built from memory and a screenshot, so they are placeholders only.

What the `.rpf` archives are (magic `RPF9`, written `9FPR`):

- **Confirmed:** a 0x40-byte header, then a high-entropy table of contents. The first 32 bytes after the header are identical in `common.rpf`, `appdata0.rpf` and `script.rpf`, which fits an encrypted table. It has not been decoded and no attempt was made to decrypt it.
- **Confirmed:** the file data itself is not encrypted. It is stored as ordinary zlib streams, one stream per 64 KiB of file. `tools/carve_rpf.py` finds the streams, joins consecutive full blocks into files and writes them out. File names are lost this way.
- `common.rpf`: 277 files, 50.2 MiB unpacked, 261 of them XML (timecycle data, vehicle points, tuning files, content change sets). Written to `rpf_out/common/` (not in git).
- `data.rpf`: 25,988 files, 668 MiB unpacked; 25,633 binary, 349 text-like, 6 XML. Not written out yet.
- Not checked: whether some files are stored raw or with another codec (those would be missed), and the other archives.

**The menu is defined in `data.rpf` — confirmed by strings found there:**

- Files starting with `RBF0` are UI definitions. They carry readable node and type names: `UIScreen`, `uiScreenHotkeyBehavior`, `openAccountPicker`, `uiInputMessageToAccountPicker`, `uiTriggeredFeedbackSound`, and the label key `DISP_ACCOUNT_PICKER` (carved files 17229, 17243, 18134, 18181).
- Text tables hold the visible strings, for example `Press ~1~ to enable screen narration. Screen Narration (Off)`, `Screen Narration Speed`, `Screen Narration Volume` (carved files 2385 and 2558; both have `0DRP` at byte 16).
- So the three prompts in the reference screenshot have a source in the files: a `UIScreen` definition with hotkey behaviours, plus label keys resolved through a text table.

### `data.rpf` unpacked and the UI definitions decoded (2 December)

`data.rpf` carves to 25,988 files (668 MiB). By signature: 15,728 with `0DRP` at byte 16 (not decoded yet; the text tables are among them), 6,698 with no recognised signature, 2,281 `PSIN`, 1,263 `RBF0`. The full carve currently lives only in the sandbox; the decoded UI files are in the project folder.

**`RBF0` format — confirmed.** `tools/rbf.py` reads it; the layout is written at the top of that file (16-bit tags with a 12-bit name index and 4-bit type, names numbered in order of first use, nodes closed by `0xFFFF`, node values as length-prefixed bytes, integers and floats stored as 64-bit). Check: 1,260 of the 1,263 files parse to exactly their last byte. The other three have a different header and are not read. Type 5 never occurs, so it is unverified.

**Decoded UI data:** `rpf_out/data_ui/` holds 1,260 readable tree dumps plus `index.csv` (not in git). What is in there:

| Root type | Files | What it is |
| --- | ---: | --- |
| `rage__fwuiPrefab` (and core/subscreen prefabs) | 628 | Reusable controls, e.g. `controls/core/checkbox` |
| `rage__fwuiAnimationNodeGraph` | 190 | UI animations |
| `UIScreen` | 136 | Whole screens, e.g. `SCRN_SettingsMenu`, `SCRN_Main`, `SCRN_SDR`, `SCRN_FinalizeOptions` |
| `CMovieSubtitleContainer` | 125 | Subtitle timing for videos |
| `UIMovieView` | 65 | Top-level views, e.g. `MV_PauseMenu_Root`, `MV_HUD`, `MV_Settings_Host`, `MV_CreditsHost` |
| `rage__fwuiFlowBlock` | 61 | Screen flow state machines, e.g. `settings_launcher_flow` with an entry point `FromBootFlow` |
| others | 55 | Feedback sounds, panels, grids, safezones, progress data |

The screens are declarative and detailed: element trees with layout in a 3840x2160 design space (`LayoutParams width="1970.0" height="1796.0"`, margins, alignment modes), data bindings, texture dictionary and texture names, input tokens (`~INPUT_FRONTEND_LB~`), narration sources, and **named** styles and colours (`MENU_SUBHEADER`, `COLOR_TEXT_LIGHT_EMPHASIS_HIGH`, `MENU_BACKGROUND_GENERAL_ART_9`).

**What the files say about the three prompts in the reference screenshot:**

- **Account Picker — confirmed source.** `SCRN_SettingsMenu` (carved file 18181) has a `uiScreenHotkeyBehavior` named `openAccountPicker` with `HintText = DISP_ACCOUNT_PICKER` and `Message = uiInputMessageToAccountPicker`; its `Enabled` and `HintVisible` are bound to `settings_menu.DataProvider.AccountPickerEnabled`. It is the only screen with that hint, so the screenshot shows the settings host screen, reached from the boot flow.
- **Screen Narration (Off)** and **Player**: no hotkey with those labels exists in any decoded screen. The narration text exists in a text table (`Press ~1~ to enable screen narration. Screen Narration (Off)`), so these two prompts are added somewhere else (another data file or code). **Unknown.**

### Text tables decoded, carver fixed, style sheet located (2 December, evening)

**Carver correction.** `tools/carve_rpf.py` first only accepted zlib streams that unpack to at most 256 KiB, which silently skipped every file stored as one large stream. Fixed: streams of any size are read. `data.rpf` now carves to **26,488 files, 1.4 GiB** (was 25,988 files, 668 MiB). The file numbers shifted, so carved files are from now on identified by their **offset in the archive**, and `rpf_out/data_ui/` was regenerated with offset-based names (e.g. `001207B000_UIScreen_SCRN_SettingsMenu.txt`). Earlier mentions of "carved file 17229 / 18181" in this file refer to the old numbering.

By signature now: 15,768 `0DRP`, 7,158 unrecognised, 2,281 `PSIN`, 1,263 `RBF0`.

**Text tables — confirmed.** `tools/text_tables.py` reads them; the layout is described at the top of that file (region records, a swiss-table style hash table, a per-string record array, and string chunks). Key = Jenkins one-at-a-time hash of the **lower-case** label.

- 14,440 tables, 4.13 million entries. Thirteen of them have exactly 36,888 entries each: the main table in 13 languages. The English one is at archive offset `0x19BE010`.
- Check: `DISP_ACCOUNT_PICKER`, `IB_SELECT`, `IB_BACK`, `IB_EXIT` and `UI_NARRATION_CHECKED` resolve to matching text in all 13 languages ("Account Picker", "Seletor de conta", "Kontoauswahl", ...).
- A first version that numbered strings by counting NUL bytes gave wrong text for some keys; the record array is the correct route. Recorded here as a failed attempt.
- Output (not in git): `rpf_out/data_text/english_main_table.csv` (36,888 key/text pairs) and `rpf_out/data_text/ui_labels.csv` (5,082 labels used in the UI definitions, with text in all 13 languages).

**The three prompts, from the files:**

| Prompt in the screenshot | Text source | Where it is attached |
| --- | --- | --- |
| Account Picker | `DISP_ACCOUNT_PICKER` -> "Account Picker" (confirmed) | `SCRN_SettingsMenu`, hotkey `openAccountPicker` (confirmed) |
| Screen Narration (Off) | English table key `85D37A2B` = "Screen Narration (Off)"; `3F3956B7` = "Screen Narration (On)". Label names for these keys unknown | not found in any screen definition |
| Player | "Player" exists under six keys; which one is used is unknown | not found in any screen definition |

The game stores "Account Picker" in mixed case; the screenshot shows capitals, so the upper-casing comes from a style.

**Style sheet — located, not decoded.** The screens refer to 615 styles and 152 colours by name. The names themselves appear nowhere else, but their lower-case hashes do: the `PSIN` file at archive offset `0x1C33F000` (589,824 bytes) contains 691 of the 767 hashes. Two more `PSIN` files hold some: `0x1C330000` (58) and `0x1C2B9000` (36). So fonts, sizes and colour values are in `PSIN` files, which are not read yet.

Still to read before anything can be drawn without guessing:

- [ ] The `PSIN` format, starting with the style sheet at `0x1C33F000` (font, size, case, colour values per style).
- [ ] Which button each input message maps to (Y for the account picker).
- [ ] Where the narration and player prompts are attached.
- [ ] The boot flow block that leads from the intro video to the settings host screen.
- [ ] The full `data.rpf` carve is only in the sandbox; write it to `rpf_out/data/` if wanted (1.4 GiB, 26,488 files).

### `PSIN` format and the UI style sheet decoded (2 December, late)

**`PSIN` format — confirmed for structure, names mostly unknown.** `tools/pso.py` reads it; the layout is written at the top of that file. In short: sections `PSIN` (data), `LSCH` (struct schema), `LENM` (enums) and `LSNS` (not read); data is a list of typed blocks; pointers are block number plus byte offset; the schema gives every struct's size and its members' offsets and types. Check: with 16-byte block alignment the blocks end exactly at the end of the `PSIN` section, and the tree walks from the root to all 1,172 styles without a bad pointer.

Two things had to be handled on the way:

- **Raw tail blocks.** The style sheet's last block (5,540 bytes) is stored uncompressed in the archive, so the carver stopped 5,540 bytes short. It was rebuilt by hand from the archive (`rpf_out/data_styles/stylesheet_001C33F000.psin`). `tools/carve_rpf.py` does **not** handle raw blocks yet, so other files whose last block is incompressible are also cut short.
- **Two array layouts** (types 0x5C and 0x52) with different field orders.

**The style sheet** (`rpf_out/data_styles/stylesheet_001C33F000.txt`, 95,346 lines):

- Root -> 5 themes: `DEFAULT_THEME` (1,111 styles) and four arcade-game themes (23, 12, 12 and 14 styles).
- Each style has a name (resolved from the names used in the UI definitions) and a list of variants; each variant has a list of property objects plus two selector values.
- Property objects seen: a text block (font reference, numbers, a 16-bit size, several enums), a colour reference (colour name plus a value that is 100 in the cases looked at), an outline/effect block, layout blocks with `width`, `height`, `padding`, `size`, `type`, `rows`, `columns`, `orientation`.

**The prompt text, read from the files.** The hint control `hud/controls/input_hints/hud_input_hint` uses the styles `BUTTON_PROMPT_TEXT_NEUTRAL_ENABLED` (label) and `BUTTON_PROMPT_ICON_ENABLED` (button icon). The first variant of `BUTTON_PROMPT_TEXT_NEUTRAL_ENABLED` contains:

| Field (name hash) | Value | Meaning |
| --- | --- | --- |
| `#4F77C288` | `#E15D6DEF` = `$font16` | the font alias (name confirmed by hash on 2 December, see "Fonts found" below) |
| `#DEFE55EE` | 1330140418 (bytes `02 55 48 4F`) | unknown |
| `#2BAED8C4`, `#5783F24C`, `#4F7D3D07` | -16.5, 0.7, 4 | unknown numbers |
| `#2A3F3AFD` | 84 | 16-bit number; text size in the 2160-line layout space is a **hypothesis** |
| colour block | `COLOR_TEXT_LIGHT_EMPHASIS_XHIGH`, 100 | text colour, by name |
| effect block | `COLOR_EFFECT_OUTLINE`, 12 | an outline or shadow |

Whether this control is the one that draws the three prompts on the settings host screen is **not established**; it is the generic hint control.

**Field names.** Schema names are hashes. A word-list pass (English dictionary, executable tokens, a typography vocabulary, common prefixes) recovered only 14 of 769: `width`, `height`, `padding`, `size`, `type`, `row`, `rows`, `column`, `columns`, `orientation`, `params`, `normal`, `background_warning`, `uivariantdisabled`. They are in `names/pso_names.txt`. So values are readable but most fields are still unlabelled.

Still to read:

- [ ] Colour values: the colour names are resolved, the RGBA behind each name is not found yet (candidate: the `PSIN` files at `0x1C330000` and `0x1C2B9000`).
- [x] The font data itself: found, vector fonts in the Scaleform font libraries (see "Fonts found" below).
- [ ] Which real font the alias `$font16` (`#E15D6DEF`) points to: the alias table is not found.
- [ ] Field names for the text block (which number is size, spacing, line height, case).
- [ ] The style `BUTTON_PROMPT_ICON_ENABLED` and how an input token becomes a button picture.
- [ ] Raw-block support in the carver.

### Search for the colour values and the font (2 December, night) — not found yet

**New tool:** `tools/rpf_file.py` reads one complete `PSIN` file from an archive at a known offset, including a raw (uncompressed) last block; the true length comes from the section headers. Check: it reproduces the hand-rebuilt style sheet byte for byte (595,364 bytes). The general carver still lacks raw-block support.

**Correction:** member type 0x14 in `PSIN` is a plain 32-bit integer, not a colour. In the style sheet dump it is printed in a colour-like form; those values (0, 1) are numbers. The style sheet contains **no RGBA values at all**: colours are only ever referenced by name.

What was looked for: the definition of the colours used by the prompt text (`COLOR_TEXT_LIGHT_EMPHASIS_XHIGH`, `COLOR_EFFECT_OUTLINE`) and the object behind the hashed reference `#E15D6DEF` in the text block.

| Where | How | Result |
| --- | --- | --- |
| `PSIN` at `0x1C330000` (67,348 bytes, 26 structs) | schema and blocks read | Holds 96 named tables that map a small integer to a hash, e.g. `COLOR_TEXT_LIGHT_EMPHASIS_XHIGH` -> {2: `#B201E8E5`, 3: `#B5E3D8B2`}. So a colour name resolves to a **second-level hash per variant**, not to RGBA. Uses map types (0x71, 0x75, 0x50) that `tools/pso.py` does not decode yet |
| `PSIN` at `0x1C2B9000` (492,648 bytes, 155 structs) | hits inspected | The hashes there are references in an unrelated 553-entry table; no RGBA |
| every carved file of `data.rpf` (26,488) | search for the second-level hashes and for `#E15D6DEF` | only the three files above |
| `data.rpf` and `common.rpf`, raw bytes | search for the same hashes and for the strings `COLOR_TEXT_LIGHT`, `colortable` | nothing |
| the executable | search for the same hashes | nothing |
| `textures.rpf`, `shaders.rpf`, `story000_restofworld.rpf`, `shared_minigame000_bvh4.rpf` | all zlib streams unpacked and searched | nothing |

The executable contains the path `platform:/data/ui/loose/main_colortable`, so a colour table file exists; it has not been located. **Unknown:** where the RGBA values and the font are stored. Candidates not searched yet: `packs.rpf` (4.6 GB), `core_restofworld.rpf` (1.2 GB), `shared_minigame000.rpf` (0.8 GB), `story000.rpf` (19 GB), or a storage form the carver cannot see (the encrypted table of contents would tell).

So the prompt's colour and font are **still not readable from the files**. What is readable so far: its text, its style name, its size-like value (84), and the names of its colour and outline.

### Big-archive search and the last three `RBF0` files (2 December, night)

**Search for the colour table and the font in the larger archives — nothing found.** Every zlib stream was unpacked and searched for the second-level colour hashes, the font reference `#E15D6DEF`, the colour-name hash, and the strings `colortable`, `COLOR_TEXT_LIGHT`, `COLOR_EFFECT_OUTLINE`.

| Archive | Size | zlib streams | Unpacked | Hits |
| --- | ---: | ---: | ---: | ---: |
| `pack/core_restofworld/core_restofworld.rpf` | 1.21 GB | 2,371 | 109 MiB | 0 |
| `pack/shared_minigame000/shared_minigame000.rpf` | 0.75 GB | 5,074 | 885 MiB | 0 |
| `packs.rpf` | 4.47 GB | 144,366 | 9,284 MiB | 0 |

Together with the earlier table, every archive except `story000.rpf`, `story000_script.rpf`, `core_bvh4.rpf`, `anim.rpf`, `navmeshes.rpf`, `audio.rpf`, `levels.rpf` and `movies.rpf` has now been searched this way. Note `core_restofworld.rpf`: only 109 MiB comes out of 1.21 GB, so most of its content is stored in a form the carver cannot see. **The colour values and the font are still unknown**, and the stream-carving route is close to exhausted for them; the remaining options are the story/level archives, or reading the archives' table of contents.

**All `RBF0` files now parse.** The three that failed have no `0xFFFB` marker and use 32-bit numbers; `tools/rbf.py` handles both variants. Check: 1,263 of 1,263 parse to their exact end. The three new dumps are in `rpf_out/data_ui/`:

- `001C29C000_InputContextStyleStore.txt` — **which input each UI message uses**, per context (`FRONTEND_CORE`, `FRONTEND_BASE`, `GAME_MENU_CORE`, ...). Example: `rage__fwuiInputMessageAccept` -> `INPUT_FRONTEND_ACCEPT`, `uiInputMessageRenameLoadout` -> `INPUT_FRONTEND_Y`. `uiInputMessageToAccountPicker` is **not** in this store, so the Y on the account-picker prompt is not explained yet.
- `001C33E000_SafeframeConfig.txt` — safe-frame profiles. `safeframe_prompts` has `SafeframeX="0.9"` and `SafeframeY="0.9"`; `default` is also 0.9; `safeframe_hud` 0.95; `safeframe_main_screen` 1.0. This is the first **file-sourced layout number for where prompts sit**: inside the central 90% of the screen.
- `001C264910_CTuningFile.txt` — an empty tuning file.

### Fonts found; converter store decoded (2 December, late)

**The game's fonts are found, as vector outlines.** `data.rpf` holds 87 Scaleform GFx movies (magic `GFX`, an uncompressed SWF container). `tools/gfx.py` reads the header and tag list and lists the fonts. All 87 are exported by name to `rpf_out/data_gfx/` with an `index.csv`; the font list is in `gfx_fonts.csv` (122 fonts).

| Archive offset | Movie | Fonts |
| --- | --- | ---: |
| `0x0A3FF000` | `gfxfontlib_chinese_simplified` | 21 |
| `0x0A983000` | `gfxfontlib_chinese_traditional` | 21 |
| `0x0ADF3000` | `gfxfontlib_efigs` (English, French, Italian, German, Spanish) | 17 |
| `0x0AE83000` | `gfxfontlib_japanese` | 21 |
| `0x0B2F2000` | `gfxfontlib_jefigs` | 21 |
| `0x0B761000` | `gfxfontlib_korean` | 20 |

The 17 fonts of `gfxfontlib_efigs`, by their own names in the file: `futura_book`, `pricedown_italic`, `gta_art_deco_regular`, `robin_pro_regular`, `machine_pro`, `gta_art_deco_condensed_heavy`, `rage_italic`, `robin_pro_bold`, `gta_art_deco_currency_condensed_bold`, `gta_art_deco_condensed_bold_monospaced`, `gta_art_deco_gamer_condensed_bold`, `gta_subtract`, `pricedown`, `bookman_oldstyle_bold`, `gta_art_deco_regular_monospaced`, `gta_art_deco_condensed_bold`, `gta_art_deco_bold`. Each is a `DefineFont3` tag with glyph outlines, a character table and advance widths (1024-unit em, coordinates in 1/20 unit). Glyph outlines are not drawn yet.

The other movies include `input_icons` (the button icons, not opened yet), `hud`, `minimap`, `phone`, `credits`, `loading_screen_00` to `_36` and the vehicle instrument sets.

**The font reference in the style sheet is an alias: `#E15D6DEF` = `$font16`.** The executable contains the strings `$font0`, `$font1`, `$font7` and `$font24`; hashing `$font0` ... `$font64` matches every font reference in the style sheet (names in `names/font_names.txt`). The style sheet uses the aliases 1, 3, 11 to 23, 25, 26 and 28 to 30. Examples: `$font16` button prompts and pickers, `$font19` prices and cash, `$font18` ammo counters, `$font26`/`$font28`-`$font30` credits.

**Unknown: which font each alias means.** There are more aliases than fonts, and the same font has a different number in each library, so the alias is not the font's number in the file. No file found so far links `$font16` to a font name: the strings `art_deco`, `robin_pro`, `fontmap`, `$font` (ASCII and UTF-16) occur nowhere in `data.rpf`, `common.rpf`, `script.rpf` or the executable outside the font libraries, and the hashes of the font names occur in no carved file. `gta_art_deco_condensed_bold` looks like the screenshot, but that is a **hypothesis**, not read from a file.

**The file at `0x1C330000` is a converter store, not a colour table.** With the two map types decoded (`tools/pso.py`: keyed list `0x71`, hash map `0x75`, 64-bit id `0x84D`), the whole file reads: 193 named entries, each turning an input value into a style or colour **name**. Dump: `rpf_out/data_styles/converters_001C330000.txt`.

- 96 entries map a small number to a name, e.g. one maps 0..5 to `COLOR_TEXT_LIGHT_EMPHASIS_XHIGH`, `COLOR_TEXT_DARK_EMPHASIS_XHIGH`, `COLOR_TEXT_DARK_EMPHASIS_HIGH`, `COLOR_STATE_WARNING_PAYMENT_APP`, ...
- 65 entries hold four names, e.g. `BUTTON_PROMPT_TEXT_NEUTRAL_DISABLED` / `BUTTON_PROMPT_TEXT_NEUTRAL_ENABLED` (which style a prompt takes when disabled or enabled).
- **Correction:** the "second-level hashes" `#B201E8E5` and `#B5E3D8B2` in the previous two sections are simply other colour names (`COLOR_TEXT_DARK_EMPHASIS_HIGH`, `COLOR_STATE_WARNING_PAYMENT_APP`). There is no second level. The searches of the other archives for the colour-name hash itself still stand: no hits.

So this file gives no RGBA values. **The colour values are still not found.**

**Other things read from the style sheet in this step**

- Enum tables were read with the wrong record size (8 bytes instead of 16); fixed. Enum values now print with all their names (still hashes).
- The value next to a colour name (100 for the prompt text) has its own type, different from plain integers. Opacity in percent is a **hypothesis**.
- One text field is a 16-bit enum with the values 0, 0x2026, 0xFFFE and 0xFFFF. 0x2026 is the Unicode ellipsis character, so this field is very likely the truncation character (**hypothesis**).
- `LSNS` section: three groups of 16-byte records with no visible structure (does not compress, shares no values with the data). Not names in clear text. Purpose unknown.
- Every byte of the style sheet's struct blocks is reached from the root, so it has no hidden font or colour table.

**Field names: no progress.** A fresh attempt on the 323 unknown names of these two files: 448,655 single words (English dictionary, executable tokens, every name in the UI definition files) and 29.5 million two-word combinations of a 3,842-word UI vocabulary, with and without `_`. Zero hits. Three-word combinations would give more chance hits than real ones, so that was not run.

**State of "no guessing" for the button prompts**

| Item | From the files? |
| --- | --- |
| Label text, style name, enabled/disabled style switch | yes |
| Font alias (`$font16`), the fonts themselves | yes |
| Which font the alias means | no |
| Colour name, outline name | yes |
| RGBA of those colours | no |
| Safe frame (0.9) | yes |
| Meaning of the text numbers (-16.5, 0.7, 4, 84) | no |

Next options: draw glyphs from `DefineFont3` so text can be rendered in the game's fonts; open `input_icons` (button icons); look for the alias table and colour table in the parts of `data.rpf` the carver cannot see (raw blocks), or via the table of contents.

### Glyphs and button icons drawn from the files (2 December, 20:30)

**Fonts render.** `tools/gfx.py` now reads the glyph outlines of a `DefineFont3` tag (SWF shape records: move, straight edge, quadratic curve) and `tools/font_sheet.py` sets a line of text with the file's own outlines and advance widths. Output: `rpf_out/data_gfx/font_sheet_efigs.svg` (exact outlines) and `.png`, one sample line in each of the 17 fonts of `gfxfontlib_efigs`. All 17 draw correctly. The two monospaced fonts (ids 10 and 15) contain digits but no letters.

**The controller button icons are found and drawn.** The movie `input_icons` (archive offset `0x117D7000`, 28,148 bytes, class path `platform_xbsx.input_icons`) holds 38 sprites named `Button_4` ... `Button_39`, `Button_58`, `Button_59`. `tools/gfx_shapes.py` reads the shapes, their fill colours and their placement inside each sprite and writes `rpf_out/data_gfx/00117D7000_input_icons_sheet.svg` and `.png`.

Read from the file:

| Sprite | Picture |
| --- | --- |
| `Button_4` - `Button_11` | D-pad, with one or more arms highlighted |
| `Button_12` - `Button_20`, `Button_58` | left stick: directions, click, plain, rotate |
| `Button_21` - `Button_29`, `Button_59` | right stick, same set |
| `Button_30`, `31`, `32`, `33` | **A, B, X, Y** |
| `Button_34`, `35`, `36`, `37` | LB, LT, RB, RT |
| `Button_38`, `Button_39` | Menu, View |

- Every icon is 64 x 64 px in the movie's own units.
- Only three fill colours occur in the whole file: white `255,255,255`, black `0,0,0` and grey `103,103,103` (the unlit D-pad arms), all fully opaque. So the face buttons are a **white disc with a black letter**, which matches the reference screenshot. These are the first colour values for the menu that come from a file.
- Some shapes also carry line styles; those are not drawn yet (`gfx_shapes.py` reports it).

**Still unknown:** which button number each prompt asks for (the link from `INPUT_FRONTEND_Y` etc. to `Button_33` is by picture only, no table found), the icon's drawn size on screen, and everything listed as "no" in the table above.

### What the carver cannot read in `data.rpf` (2 December, 21:00)

`tools/rpf_gaps.py` lists every part of an archive that is not inside a complete zlib stream. For `data.rpf` (481,544,304 bytes):

| | Count | Bytes |
| --- | ---: | ---: |
| Complete zlib streams (readable) | 28,509 | 423,279,355 stored, 1,403,250,069 unpacked |
| Unread regions of 32 bytes or more | 377 | 19,852,797 |
| ... of those with entropy above 7.5 bits/byte | 324 | 18,720,321 |
| ... of those starting with a zlib header that then breaks off | 213 | 9,378,319 |

So about 4% of the archive is unread, and nearly all of it looks random.

What is known about these regions:

- All start on a 16-byte boundary, like normal files.
- 39 of them end in a readable trailer: `LGID` (8 bytes), `LRSC` (88 bytes, containing `0DRP`), `CHKS` (20 bytes). So they are complete files with a plain trailer and an unreadable body.
- The 213 that start like a zlib stream unpack correctly for a while (a few hundred bytes up to about 64 KiB of output) and then fail. They are not simply truncated: the bytes after the failure point are random-looking.
- No shared keystream: XOR of two unrelated regions is random. Two regions with the same first 20 bytes turned out to be identical copies of one file.
- 16-byte blocks repeat at 16-byte alignment far more than random or compressed data would (one block 42 times, another 41 times). That fits a block cipher applied block by block. **Hypothesis: these files are encrypted**; a different compression codec is not ruled out.
- An earlier search of the raw archive bytes for the colour and font names found nothing, so the two missing tables are not in these regions in plain form.

**Lead:** three unread regions sit in the same part of the archive as the style sheet (`0x1C33F000`) and the converter store (`0x1C330000`): `0x1C311800` (50,992 bytes), `0x1C3360F0` (30,892 bytes) and `0x1C358AD0` (5,656 bytes). The colour table (`main_colortable`) and the font alias table are expected in that neighbourhood. That they are among these three is a **hypothesis**.

**Conclusion:** stream carving is exhausted for `data.rpf`. Everything it can show has been read; the colour values and the font alias table are not in the readable 96%. Reading the rest means working out how these files are scrambled (and the same would open the table of contents). That has **not** been attempted; it is the owner's call.

Correction to an earlier note: `tools/carve_rpf.py` "cannot see raw blocks" is only a small part of the story. Plain uncompressed data makes up very little of the unread space.

### Prompt row set with the game's own font and icons (2 December)

`tools/build_prompt_row.py` draws the bottom-right prompt row at 1920x1080 from the files: the glyph outlines and advance widths of `gfxfontlib_efigs` font 16 (`gta_art_deco_condensed_bold`, chosen with the font id as an argument), the `Button_33`/`32`/`30` icons from `input_icons`, the stage size of those movies and the 0.9 safe frame. Each input in the script is tagged FILE (read from the files), SHOT (measured from the reference screenshot because no file value is known) or ASSUMED (a layout rule chosen there, neither read nor measured: the icon is centred on the capital letters and its lower edge sits on the safe frame). It writes `menu_rebuild/prompt_row_font16.svg` / `.png` and `menu_rebuild/prompt_assets.js` (all 512 glyphs of the font, all 38 button icons, the layout values). The SVG, PNG and JS are extracted data and are not committed.

`menu_rebuild/index.html` is now **draft 3**: it reads `prompt_assets.js` and sets the row itself in an SVG in 1920x1080 stage units, in the same 16:9 box as the video. So the labels use the game's letters, `?player=Name` and the X toggle (Off/On) still work, and `?menu` skips straight to the menu screen. No stand-in system font is used any more.

Compared with the reference screenshot:

- The row ends 96 px from the right edge (where the 0.9 safe frame puts it); the screenshot shows about 63 px (3.3%). Either the prompts use a different safe frame or margin, or the screenshot is not 1:1. **Open.**
- The row is about 10% wider than in the screenshot (698 px against about 632 px), so the SHOT values for text size or gaps are a little large.
- That font 16 is the font `$font16` means is still a **hypothesis**; the letters match the screenshot by eye.
- `Screen Narration (On)` is built by replacing `Off` in the label; the "On" string has not been looked up in the text tables.

### The viewer decodes `.ttpf` textures (2 December)

The Rust viewer now opens `.ttpf` stores and shows their textures in its window, using the same rules as the verified Python tools:

- `src/gfx10_tile.rs`: port of `tools/gfx10.py` (bit patterns, mip-tail placement, size model, detiling). It was a pass-through before.
- `src/etpf.rs`: parses the decoded first chunk (as `parse_etpf` in `tools/ttpf.py`), including the name hashes, and computes each record's span.
- `src/bcpack.rs`: BCPack codecs 3, 4, 5 and 7 added next to BC1, through bcpack-rs (the same library the `bcpack` CLI comes from).
- `src/texture.rs`: `TextureStore` opens a store, decides per record what `preview_spans.py` decides (format, chunk codecs, swizzle table, size model, arrays), and decodes mip 0 of slice 0 to RGBA with bcpack-rs's block decoders.
- Viewer: Up/Down step through the textures of the selected store, PageUp/PageDown by 50; `--ttpf <file> [--record n]` or `run_viewer.bat <file.ttpf>` opens one store without scanning.

**Check against the Python previews** (`src/bin/texture_check.rs`, which reads the exported spans and the preview PNGs, read only):

| | Records checked | Result |
| --- | ---: | --- |
| `ttdb_graphics` | 912 of 912 | every record Python drew is drawn; RGBA8, BGRA8, BC4, BC5, BC7, RGBA16F identical; BC1/BC3 differ by at most 1 per channel; the same 4 records are skipped (3 size-model mismatches, 1 multi-plane array) |
| `ttdb_ui` | 663 of 10,013 (records 0-249, 5000-5199, 9813-10012, and all 13 A8 records) | same picture; A8 identical; the same 4 A8 records skipped (no 1-byte 64 KiB pattern) |

The two kinds of difference are decoder conventions, not layout errors:

- BC1/BC3 off by 1: rounding of the interpolated colours differs between Pillow and bcpack-rs.
- `ttdb_ui` record 212 (BC7 32x32): mip 0 lies on all-zero BC7 blocks, which are invalid. bcpack-rs decodes them as transparent black, as the Direct3D specification says; Pillow as opaque black.

Not tested end to end: reading chunks straight from a `.ttpf` inside the viewer (the check uses the spans exported by `tools/export_spans.py`). That path uses `rds5.rs`, which the probes already use, and the same bcpack-rs decoder as the Python export. The window itself has not been run here; it needs a Windows build on the owner's PC.

### Intro video plays in the menu page (2 December)

- `tools/convert_bink.py` converts Bink 2 files to MP4 by calling the RAD Video Tools converter on the owner's PC (`radvideo64.exe BinkConv <in.bk2> <out.mp4>`). With no arguments it converts intro movie 177 to `movies_out/menu/menu_intro_movie_177.mp4`. RAD Video Tools are not part of the project; Bink 2 cannot be decoded in the browser or in the Rust viewer because no open decoder exists (FFmpeg still reports "Bink 2 video is not implemented") and RAD's decoder library is licensed with the Bink SDK.
- **Confirmed by the owner (2 December):** `menu_rebuild/index.html` (draft 3) plays the converted intro and then fades to the menu screen with the three prompts, and it looks right to the owner.
- Owner (2 December): the game scales the intro video to fit a 1920x1080 window. That matches the 1920x1080 stage of the UI movies; the page shows video and prompts in the same 16:9 box.
- **Owner (2 December): the Screen Narration (X) prompt only shows on the first launch.** Later launches show two prompts, Account Picker (Y) and Player (A) (owner's second screenshot, 640x361 with the window title bar, running in "Victory" on the PC). The page now does the same: three prompts on its first visit, two after that; `?firstlaunch` forces the first-launch screen, `?reset` makes the next visit a first launch again.
- **Correction from the owner (2 December): the account picker screen comes before the intro, not after it.** Real start-up order: account picker screen (the prompts) -> pressing A (Player) starts intro movie 177 -> settings menus -> the game itself, which opens with a cutscene. So the screen in both reference screenshots is the account picker screen, and the "menu after the intro" assumed in drafts 1 to 3 does not exist. `menu_rebuild/index.html` is now **draft 4** in that order: prompts first, A or Enter starts the intro, Esc goes back; after the intro a plain placeholder says the settings menus are not rebuilt yet. `?intro` starts with the video.
- Compare mode in the page: R lays a screenshot of the real screen over the menu, T switches it between half and full opacity, `?ref=<image>` picks the screenshot. The current reference (640x351) is not exactly 16:9, so it is stretched slightly; a full-resolution capture is needed for measuring.
- Still open for the menu: the exact text and icon size and gaps (the row is about 10% wider than in the screenshot and 33 px further from the right edge), the colour values and the `$font16` font alias (not in the readable part of `data.rpf`), and the timing and length of the fade, which is a 0.6 s stand-in.

### Screens laid out from the game's UI definitions (2 December, night)

The menus are not measured from screenshots any more: the page lays screens out from the decoded `UIScreen` files.

- `tools/ui_export.py <screen> [...]` reads a screen dump (`rpf_out/data_ui/`), resolves its texts (`rpf_out/data_text/ui_labels.csv`) and the styles it uses (`rpf_out/data_styles/stylesheet_001C33F000.txt`: font alias, size, colour names, gradient stops and angle) and writes `menu_rebuild/ui_screens.js` (extracted data, not in git).
- `menu_rebuild/ui_layout.js` lays the element tree out like the game's fwui system describes it, XAML-style: measure and arrange in the 3840x2160 design space, margins, min/max, content modes (`AUTO` = size to content, `RAW` = the given size), alignment, grid rows/columns (`PIXEL`, `AUTO`, proportional), stack panels, viewbox (uniform scale), safe zones. Texts are set with the game's glyphs, with `~n~`, `~b~` and `~INPUT_...~` tokens. The D key outlines every element with its name and lists every stand-in.
- Vocabulary across all 756 screen, prefab, grid, panel and safe-zone files (inventory, 2 December): 39 element types, most of them `UIRectangle`, `rage__fwuiPanel`, `UIText`, `UIImage`, `rage__fwuiGrid`, `rage__fwuiStackPanel`; 10 layout attributes; 4 content-mode and alignment enums; grid tracks `SIZING_TYPE_PIXEL`, `SIZING_TYPE_AUTO` or proportional.

**Boot screens in the files.** The start-up screens are a group `boot_flow_new` (breadcrumb and policy-text controls, `SCRN_FinalizeOptions`, a boot copy of `SCRN_SDR`) bound to `boot_flow.dataProvider`; the settings menu is entered from start-up through `settings_launcher_flow`, entry point `FromBootFlow`, and `settings_flow` checks whether the app `boot_flow` is active. The `boot_flow` flow block itself is not among the decoded files, so the order of the boot screens is **unknown**.

**First screen: `SCRN_FinalizeOptions`** ("Finish setup?", body text with button tokens, Continue / Back / Settings hotkeys). The page now shows it after the intro (draft 5); A, B and the Menu key lead to plain placeholders.

**Two style values decoded (strong candidates):**

- Text size: the style "size" (`#2A3F3AFD`) is the **line height** (ascent + descent) in 2160-line units. For `BUTTON_PROMPT_TEXT_NEUTRAL_ENABLED` (84) this gives capitals of 22.3 px at 1080p; measured in the screenshot: about 22 px. Read as the em size it would be 29.4 px.
- Icon size: `BUTTON_PROMPT_ICON_ENABLED` has `#10E237DF = 64`, i.e. 32 px at 1080p; measured: about 30 px; the icon movie's own size is also 64.
- `tools/build_prompt_row.py` now takes both from the style sheet (tagged STYLE) instead of the screenshot.
- Gradient angle: -90 runs left to right (`DIVIDER_LIGHT_GRADIENT_FADE_LEFT` / `_FADE_RIGHT` both use -90 and are transparent at opposite ends). Other angles: hypothesis.

**Stand-ins on this screen (listed in the page with D):** colour values (only names are in the files; white for light text and lines, the screenshot background for everything else), the font behind `$font11` and `$font12` (font 16 drawn), the bold variant for `~b~`, the button for `INPUT_16` (an empty ring), the background art `MENU_BACKGROUND_SETTINGS_ART` (its 8-byte reference matches no texture name hash in `ttdb_graphics` or `ttdb_ui`), the hotkey row (drawn like the account picker row, in the order the screen lists the hotkeys), and the screen's `Alpha="0"` start (faded in by an animation in the game).

**Next:** `SCRN_SettingsMenu` needs prefab instances (list items, tab shards) and its list contents, which the game fills at runtime from data.

### Style layout blocks decoded; Brightness screen from the files (2 December, night)

**Layout fields in the style sheet — strong candidate.** Styles can carry layout (`params: #6FEC1103`) and grid tracks, but their field names are stored as unnamed hashes (joaat of the obvious names gives no match, and the enum value names differ from the screen files: `SIZING_TYPE_PIXEL` = `#26087D8B` there, `#84D7A473` here). Mapped from values across 602 layout blocks:

| Hash | Field | Evidence |
| --- | --- | --- |
| `#5137B1BD`, `#21BB0C13`, `#1B59899C`, `#D3BCA472` | left, top, right, bottom margin | `SETTINGS_LAYOUT_DEFAULT_INFO` top 56 / right 64 with right alignment, mirroring the settings list's left 64 / top 56; `PROMPT_PICKER_VERT_LINE_TOP` top 4 with top alignment, `_BOTTOM` bottom 4 with bottom alignment |
| `#DACCF529` | maxWidth | `MENU_LISTITEM_LAYOUT_PARAMS` 1920; the Brightness item in `SCRN_SDR` repeats it inline as `maxWidth="1920.0"` |
| `#7C4AC5F2` | minHeight | same style 128; inline `minHeight="128.0"` |
| `#11510DCB` | maxHeight | `INFO_PANEL_IMAGE_DEFAULT` 797 (a 16:9 image 1416 wide) |
| `#756E09E3` | minWidth | the remaining field; only 3 uses |
| `#9B74E628`, `#001098C1` | width / height content mode: 0 RAW, 1 AUTO, 2 not set | 0 exactly where width/height are given |
| `#C59856D1`, `#F9B3E658` | horizontal / vertical alignment: 0 left/top, 1 center, 2 right/bottom, 3 stretch, 4 not set | as above |
| track `type` | 0 AUTO, 1 PIXEL, 2 proportional | `shops/controls/list_item_store` spells out the same tracks: `size="1286.0"` without type (proportional), row `minSize="128.0"` AUTO |
| track `#EBB52731`, `#DF03D633` | minSize, maxSize (32678 = none) | row min 128 above |

Field order equals the screen files' LayoutParams: margins, maxWidth, maxHeight, width, height, minWidth, minHeight. 3.40282e+38 means "not set". `tools/ui_export.py` applies this; the layout engine puts the style's layout under the element's own values (precedence: **assumption**).

**Bindings.** `ui_export.py` now exports every binding (target member, data path, converter). `ui_layout.js` evaluates them against a data model: `Visible`, `Text`, `RawText`, `Style`, `Alpha`, meter values and colours, and hotkey `Enabled`/`HintVisible`; converters `BoolHashValue`, `BoolConstString`, `BoolValue` (with target, `NOT_EQUAL`, `Invert`), `IntHashStringDictionary`, `IntIntDictionary`, `SettingsCategoryStyle`. Values the game's code supplies get page stand-ins, listed with D.

**Start-up screens in the files.** Labels `BOOTFLOW_*` (12) name them: Brightness (`SCRN_SDR`, boot copy at `0x11D5E000`, id `screen_boot_flow_sdr`), Safe Zone (`SCRN_Safezone_Calibration`), Finish setup (`SCRN_FinalizeOptions`), and a sign-in confirmation ("Welcome ~1~"). **Owner (2 December):** after the intro the game shows **Brightness**; Safe Zone and the sign-in screen were not seen (Safe Zone is probably skipped on console).

**`menu_rebuild/index.html` draft 6:** intro -> Brightness (`SCRN_SDR`, Left/Right change the value, A continues, B goes back) -> Finish setup? -> placeholders. That Finish setup follows Brightness is **not confirmed**.

- The Brightness value, range and step come from `sdr_calibration.brightnessSetting` in code; the page uses 50, 0-100, step 1 (stand-ins).
- The calibration symbol is drawn by a code behaviour (`uiSdrCalibrationTextureRenderBehavior`) from texture dictionary `hdr_sdr_calibration`, textures `foreground_hdr` and `background_hdr`. Their name hashes (`40281F6EC2248455`, `B6B3CB5FB15D35F6`) are in none of the three exported stores (`ttdb_graphics`, `ttdb_ui`, `platform`); lead: the other `.ttpf` stores in the dump.

**Settings menu (`SCRN_SettingsMenu`).** Its tab row binds to `settings_menu.DataProvider.Categories` and its list to `DataProvider.ItemSource`; each entry picks one of 14 list-item prefabs by type (Stepper, Slider, Toggle, LanguageSelect, ...). The contents are not in the screen files, but they are in the game files (owner's point, confirmed):

- **The `SETTINGS` text table — confirmed.** The settings flow loads a text resource `SETTINGS`. It is the `0DRP` text table at `data.rpf` offset `0x1B83010` (English, 823 strings; the other 12 languages follow at `0x2631010`, `0x3106010`, ... and `0x5BFA010` ... `0x9D60010`). It is the only file besides its translations whose keys include `MO_RDF` and `MO_PREVIEW_PAUSE`. It holds every setting name, description and value name ("Vibration & Haptics Strength", "Minimap Blip Size", "Fast Walk", ...). A copy of the English file is kept as `rpf_out/data_text/settings_text_table_english_001B83010.bin` (not in git). The main English table decoded earlier has none of "Controls", "Gameplay", "Graphics", "Vibration".
- **The menu definition is compiled into the executable — confirmed.** Searching every carved `data.rpf` file for the 823 label hashes finds only the text tables and the converter store (`PSIN` at `0x1C330000`, 153 hashes: value lists per setting, e.g. movement speed 0-3 -> Walk, Fast Walk, ...). `game_scarlett_master.exe` contains 494 of the 823 hashes:
  - **Tab order** at file offset `0x023A4A11`: six consecutive `mov r9d, imm32` with the hashes of **Controller, Gameplay, Display, UI, Audio, Account**.
  - **The settings table** at `0x06C56254` - `0x06C5850C`: 543 label hashes (387 distinct) in menu order, a subheader, label and description per setting, e.g. Volume: Master Volume, SFX, UI, Dialogue, Music, Media; Narration: Audio Descriptions Volume; Setup: Tinnitus Reduction, Mono Audio, Mute Licensed Music, Vehicle Radio, GPS Voice, Audio Descriptions; then camera, controls, assists, HUD, notifications, reticle and prompts, display, readability, high-contrast shaders, autosave, units, language, screen narration, HDR and brightness calibration (181 settings with a description).
  - Other code regions: the account and legal entries (`0x0239CA67`, `0x0263BC3A`), the controller preview groups (On Foot, Aiming, Melee, Land / Water Vehicles, Aircraft, Bicycle, Swimming, Parachute), a sorted lookup of subheaders (`0x03249834`), and a table of per-choice descriptions (`0x061947AC`).
- `tools/settings_table.py <exe> <SETTINGS table> [out.csv]` lists the settings table (located automatically as the densest run of label hashes) -> `rpf_out/settings_table.csv`.
- **Not decoded yet:** the record layout. Records differ in length; besides the hashes they hold small integers (e.g. 10 before each volume entry, 3 or 0 after the subheader) and other 32-bit values that are not text labels (probably setting ids and value lists). Which subheader belongs to which tab, and each entry's control type, follow from that layout. A first, heuristic grouping is in `rpf_out/settings_sequence_draft.txt`; its subheaders are partly wrong.
- To reproduce: `python tools/carve_rpf.py carve <dump>/data.rpf <dir>` (26,488 files), then the two tools above.

**How the settings are stored — decoded (2 December, late; with the owner's approval a disassembler, capstone, was installed in the Linux shell):**

- Every setting is a **C++ object of its own generated class**. Its values sit in `.data` (`0x06C561D8` - `0x06C58F84`, 364 objects) as a **sparse property bag**: only the properties that are set are stored, which is why the "records" have different lengths.
- Each class has a 32-byte **vtable** in `.rdata` (`0x06553D20` ...). Its second entry is a generated **accessor**: given a property id in `edx` it returns the address of that property (`cmp dword ptr [rip+slot], edx; jne; lea rax, [rip+field]; ret`, one block per property). Example `0x141408DA0` for "SFX".
- The slots hold **property ids** assigned at start-up from a counter (`0x14ABCE170`) by a static initializer (`0x145C372DD` ...: base+1 -> slot `...5378`, base+2 -> `...537C`, base+4 -> `...5374`, base+0xA -> `...5348`, base+0xB -> `...534C`, ...). No property names are stored, only type descriptors.
- Property meanings (from the values, **strong candidates**): `5348` label, `534C` description, `5374` subheader, `537C` setting id (unique), `4AC4` number of slider steps (10, 20, 5), `53A0` small integer, probably the default value, `4ABC` 2/3, `5380` a grouping hash (same for Audio and Screen Narration; not the tab). Others (`5378`, `BBA0`, `4AC0`, `5408`, ...) are **unknown**.
- The objects are listed **in display order** as runs of vtable pointers inside a compiled data blob in `.data` (`0x06C30EC8` - `0x06C37B60`). Each run is one list; it is preceded by a block header with a hash and a size and pointers to other blocks. 35 lists, e.g. Audio (15 items: Volume, Narration, Setup), camera (19 + 3 + 7), Control Scheme (2), sensitivity (11 controller, 11 mouse), Inverted Controls (6), Vibration (1), assists (6), Accessibility (25), Controller Features (7), HUD (7 + 5 + 37 + 3 + 7), Display (26), Autosave/Units/Language (12), HDR (25), and account lists whose labels are in other text tables.
- `tools/settings_decode.py <exe> <SETTINGS table> [english_main_table.csv] [out.json]` does all of this (19 s) and writes `rpf_out/settings_menu.json` (not in git).
- **Tabs — confirmed.** The function at `0x1423A5592` (file `0x023A4992`) adds the categories in order with one call each to `0x1423A5790`: a category id (written to the stack), a hash in `r8` (not a text label; icon or page id?), the label hash in `r9`:

  | Order | Category id | Label |
  | --- | --- | --- |
  | 1 | `1B243ADF` | Control Scheme (`67E19153`, main table) |
  | 2 | `85556C49` | Controller |
  | 3 | `BD09C566` | Gameplay |
  | 4 | `8CB118F1` | Display |
  | 5 | `E1FAE40B` | UI |
  | 6 | `B2A81841` | Camera (`41E83561`, main table) |
  | 7 | `B86613FF` | Audio |
  | 8 | `5926D505` | Account (only added when the check at `0x14220EE40` returns false) |

  The category ids are the values of property `5380`, so `5380` is a setting's **tab**. About 100 settings carry it, in blob order, e.g. Audio: the 15 audio items plus Screen Narration and its Volume, Speed and Voice; Gameplay: the six aim assists, then Accessibility, Movement and Combat (23); Display: Visual Effects, Safe Zone, High Contrast Shaders, HDR, Brightness Calibration; UI: Scaling & Readability, Units of Measurement, Language; Camera: Weapon Sway, Camera Shake, Phone Display (with its choices First Person / Cinematic).
- Some tab entries have only a subheader and no label: **links to sub-pages**, e.g. Controller: Aim & Look Sensitivity, Controller Features; UI: Player & Vehicle Status, Navigation, HUD, Activities, Prompts. The sub-lists (sensitivity, controller features, minimap/compass, player vitals, the HUD lists) carry no `5380`.
- **Open:** where the ~190 settings without `5380` go (the camera follow settings, for example, are surely on the Camera tab), which list each link opens, the control type per setting, value ranges and option lists. Next step: the code that builds a tab's list (it must query property `5380` through the accessors) and the block headers in front of each list.


### Failed experiments

- Linear (row-major) decoding of any resource: wrong, all data is swizzled.
- The 4 KiB bit patterns applied to 64 KiB blocks: wrong, the low bits differ.
- Per-slice mip chains for arrays: wrong, tails are grouped first.

### Open items

- [x] BCPack: handled by the `bcpack` CLI from bcpack-rs for codecs 1, 3, 4, 5 and 7.
- [ ] What the 771 small mode-2 uncompressed records are.
- [ ] Cube maps with a non-tail mip (records 86, 177) and the R16F array (901).
- [ ] Meaning of `stream_meta` (its low bits equal the page count of the packed part in the cases checked), `tail`, and the data after the record table in the ETPF block.
- [x] Port the layout from `tools/gfx10.py` into `src/gfx10_tile.rs` and wire `etpf.rs` / `texture.rs` into the viewer (2 December, see "The viewer decodes `.ttpf` textures").
- [x] Run the tools on `ttdb_ui.ttpf`.
- [ ] Run the tools on the remaining `.ttpf` files.
- [x] Find where resource hashes live (u64 table after the descriptors).
- [x] Identify the hash function (MurmurHash3_x64_128 h1, seed 0, lowercase name).
- [ ] Grow the name list (bigger word lists, more categories) to name the menu assets.
- [ ] 64 KiB swizzle pattern for 1-byte elements (4 A8 records in `ttdb_ui`).

---

# 5. Current findings and open questions

The following points are established or still under investigation.

| Question                                             | Status                        |
| ---------------------------------------------------- | ----------------------------- |
| Is the file an RDS5 container?                       | Confirmed                     |
| Is the first chunk ETPF metadata?                    | Confirmed                     |
| Are there 912 ETPF records?                          | Confirmed                     |
| Do all 912 records map to payload chunks?            | Confirmed in current tests    |
| Can all 912 referenced resources be exported?        | Yes, all 912 full spans complete (BCPack via bcpack-rs) |
| Are entries 81, 96 and 109 grayscale after decoding? | Confirmed                     |
| Is BC4_UNORM the correct texture format?             | Confirmed (entries 81/96/109 are font atlases) |
| Are all resource dimensions known?                   | Yes, from the descriptor (strong candidate) |
| Are Descriptor A and B understood?                   | Mostly (strong candidate); `stream_meta` and `tail` open |
| Is the complete BCPack implementation validated?     | Using bcpack-rs: BC3/4/5/7 exact per its docs, BC1 fitted |
| Are model and material formats identified?           | No                            |
| Are UI assets identified?                            | 10,000 of 10,013 `ttdb_ui` textures previewed; only hashes known, menu assets not yet singled out |
| Can the original main menu be reconstructed?         | Not yet; it is video-based and the videos are now extractable |

---

# 6. Remaining milestones

The following roadmap defines the remaining work.

## Milestone 6 — Complete texture format identification

**Status: Next priority**

Goals:

- [ ] Verify BC4 decoding against a known-good reference.
- [ ] Investigate Xbox-specific texture tiling and swizzling.
- [ ] Determine whether the texture data is linear or tiled.
- [ ] Identify actual width and height values.
- [ ] Investigate mipmap storage.
- [ ] Determine whether resources contain multiple texture surfaces.
- [ ] Test BC1, BC3, BC4, BC5, BC6H and BC7 where appropriate.
- [ ] Build a reliable automated texture detector.
- [ ] Generate previews for all identified textures.

**Deliverable:** A reliable texture extraction and preview pipeline.

## Milestone 7 — Understand resource descriptors

**Status: Pending**

Goals:

- [ ] Analyse Descriptor A across all 912 records.
- [ ] Analyse Descriptor B across all 912 records.
- [ ] Analyse TAIL values.
- [ ] Group resources by descriptor patterns.
- [ ] Correlate descriptor values with resource sizes.
- [ ] Identify possible dimensions, formats, flags, and resource types.
- [ ] Determine whether descriptors encode texture or other asset metadata.

**Deliverable:** Documented ETPF descriptor structure and resource classification rules.

## Milestone 8 — Complete resource classification

**Status: Pending**

Goals:

- [ ] Scan every exported resource.
- [ ] Identify texture resources.
- [ ] Identify model and geometry resources.
- [ ] Identify material definitions.
- [ ] Identify shader and rendering data.
- [ ] Identify UI textures, icons, fonts, and interface elements.
- [ ] Identify audio resources.
- [ ] Identify animation and skeleton data.
- [ ] Identify lookup tables and other metadata.
- [ ] Build a searchable resource catalogue.

**Deliverable:** A resource database with identified types, properties, and preview links.

## Milestone 9 — Model and geometry extraction

**Status: Pending**

Goals:

- [ ] Find geometry-related resources.
- [ ] Identify vertex buffer layouts.
- [ ] Identify index buffer layouts.
- [ ] Determine vertex attribute formats.
- [ ] Identify coordinate systems and transformations.
- [ ] Identify mesh boundaries and submeshes.
- [ ] Reconstruct mesh geometry.
- [ ] Export test models to OBJ or glTF.
- [ ] Validate model appearance in Blender.

**Deliverable:** A working model extraction pipeline.

## Milestone 10 — Materials and shaders

**Status: Pending**

Goals:

- [ ] Identify material definitions.
- [ ] Determine texture-to-material relationships.
- [ ] Identify shader references.
- [ ] Understand material parameters.
- [ ] Determine normal, roughness, metallic, and mask channel usage.
- [ ] Reconstruct materials in Blender or a custom renderer.
- [ ] Validate reconstructed materials against original game visuals.

**Deliverable:** Reconstructed materials and texture assignments.

## Milestone 11 — UI and main menu asset discovery

**Status: Pending — major project milestone**

The objective is to identify the resources responsible for the original game interface.

Goals:

- [ ] Locate UI-related texture resources.
- [ ] Locate icons and menu graphics.
- [ ] Locate fonts and text rendering resources.
- [ ] Identify menu backgrounds.
- [ ] Identify buttons and interface states.
- [ ] Identify menu layout or configuration data.
- [ ] Identify animations and transitions.
- [ ] Identify relevant shaders and effects.
- [ ] Map resources to visible menu elements.

**Deliverable:** A complete inventory of the original main menu's visual resources.

## Milestone 12 — Main menu reconstruction

**Status: Pending**

Goals:

- [ ] Reconstruct the original menu background.
- [ ] Reconstruct buttons and navigation elements.
- [ ] Reconstruct typography.
- [ ] Reconstruct icons and graphics.
- [ ] Reproduce positioning, scaling, and alignment.
- [ ] Recreate visual effects.
- [ ] Recreate transitions and animations where possible.
- [ ] Match original colours, lighting, and rendering.
- [ ] Compare the reconstruction against original screenshots.

**Deliverable:** A visually accurate reconstruction of the original main menu.

## Milestone 13 — Complete asset reconstruction toolkit

**Status: Pending**

Goals:

- [ ] Consolidate the Rust extraction tools.
- [ ] Implement reliable decoders for identified formats.
- [ ] Add automated resource detection.
- [ ] Add batch texture conversion.
- [ ] Add model export.
- [ ] Add metadata inspection.
- [ ] Add resource relationship analysis.
- [ ] Add useful error reporting and validation.
- [ ] Document supported and unsupported formats.
- [ ] Create reproducible extraction reports.

**Deliverable:** A reusable Xbox game asset research and reconstruction toolkit.

---

# 7. Recommended development priorities

The order of work matters. We should avoid attempting to reconstruct models or menus before understanding how the underlying resources are stored.

Recommended priority:

| Priority | Task                         | Reason                                             |
| -------- | ---------------------------- | -------------------------------------------------- |
| 1        | Verify texture decoding      | Establish a trustworthy visual extraction pipeline |
| 2        | Decode descriptors           | Understand resource types and properties           |
| 3        | Classify all resources       | Find important assets efficiently                  |
| 4        | Extract UI assets            | Directly supports the main menu goal               |
| 5        | Extract models and materials | Supports complete scene reconstruction             |
| 6        | Reconstruct the main menu    | Combines the discovered assets                     |
| 7        | Complete the toolkit         | Makes the research reproducible                    |

---

# 8. Research rules

To keep the reverse-engineering process reliable, follow these rules:

1. Never label an unknown format as confirmed based on file size alone.
2. Keep confirmed facts separate from hypotheses.
3. Preserve original extracted binary files.
4. Never modify the original game dump during analysis.
5. Record the exact resource ID and record index for every finding.
6. Keep decoding scripts reproducible.
7. Verify decoded images visually and statistically.
8. Validate compression and texture formats against independent evidence.
9. Record failed experiments as well as successful ones.
10. Do not discard unknown resources just because they cannot currently be decoded.

### Evidence levels

Use these labels throughout future reports:

- **Confirmed:** Supported by direct structural evidence or repeatable validation.
- **Strong candidate:** Multiple observations support the interpretation, but independent verification is missing.
- **Hypothesis:** Plausible explanation requiring further testing.
- **Unknown:** Not yet understood.

---

# 9. Important files and outputs

| File / Directory                    | Purpose                        |
| ----------------------------------- | ------------------------------ |
| `src/rds5.rs`                       | RDS5 parser                    |
| `src/bcpack.rs`                     | BCPack-related decoding        |
| `src/bin/resource_dump_probe.rs`    | Resource extraction probe      |
| `resource_dumps/resource_index.csv` | Resource catalogue             |
| `resource_dumps/`                   | Exported resource binaries     |
| `texture_candidates/`               | Candidate texture resources    |
| `texture_previews/`                 | Decoded image previews         |
| `ttpf_reports/`                     | Container and metadata reports |
| `tools/`                            | Python span export, detiling, preview and name-hash tools |
| `names/known_names.txt`             | Texture names recovered so far |
| `tools/carve_bink.py`, `movies_index.csv` | Bink 2 video index and extraction from `movies.rpf` |
| `movies_out/`                       | Extracted `.bk2` videos (not in git) |
| `menu_rebuild/`                     | Main-menu reconstruction page (placeholder drafts); `assets/` holds game-derived images and is not in git |
| `tools/carve_rpf.py`, `rpf_out/`    | Extraction of zlib-stored files from RPF9 archives (`rpf_out/` not in git) |
| `tools/rbf.py`, `rpf_out/data_ui/`  | RBF0 reader and the 1,260 decoded UI definition dumps |
| `tools/text_tables.py`, `rpf_out/data_text/` | Text table reader; English main table and resolved UI labels |
| `tools/pso.py`, `rpf_out/data_styles/` | PSIN reader; the decoded UI style sheet |
| `tools/rpf_file.py`                 | Reads one complete PSIN file from an archive offset, raw tail included |
| `resource_spans/`, `resource_spans_ui/` | Full-span resource binaries and `span_index.csv` |
| `span_previews/`, `span_previews_ui/` | Detiled mip 0 previews and `preview_index.csv` |

The exact paths should be updated if the project structure changes.

---

# 10. Current project checkpoint

**Last documented checkpoint: 2 December 2026**

We have successfully:

- Analysed the RDS5 container structure.
- Located and interpreted the ETPF metadata header.
- Parsed 912 resource records.
- Mapped all 912 records to payload chunks without mismatches.
- Exported all 912 referenced resources.
- Generated a resource index.
- Investigated multiple resource types.
- Identified three 512 KiB resources that decode into different grayscale 1024×1024 images using the current BC4 decoder.
- Identified repeated compressed blocks and row-aligned patterns in one of those resources.

Later on 2 December (see the Milestone 6 update):

- Decoded the ETPF record layout and exported all 912 resources as full spans.
- Recovered the swizzle layout and produced 118 verified previews; BC4 is confirmed.

**Current next task:**

All 10,013 `ttdb_ui` textures are exported and 10,000 are previewed. The main menu turned out to be video. 515 Bink 2 videos are indexed from `movies.rpf` and the 14 highest-resolution ones are copied to `movies_out/`. Next: the owner plays them to identify the six-star intro and the menu loop; then find the two button prompts and reconstruct the menu around the video.

---

# 11. Final objective

The ultimate goal is to go from this:

```text
Original game container
        |
        v
RDS5 parser
        |
        v
ETPF metadata parser
        |
        v
Resource extraction
        |
        v
Resource classification
        |
        v
Texture / model / material decoding
        |
        v
Asset relationship reconstruction
        |
        v
Original game asset reconstruction
        |
        v
Main menu reconstruction
```

The project is successful when we can reliably extract, identify, decode, and reconstruct the assets needed to reproduce the original game's visual presentation, including its main menu.

**The immediate focus is understanding the remaining binary formats and building a verified extraction pipeline.**
