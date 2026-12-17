# Development guide

## Prerequisites (Windows)

| Tool | Why | Check |
|---|---|---|
| Rust (stable, MSVC) | everything in `crates/` and `apps/` | `cargo --version` |
| Visual Studio Build Tools (C++ workload) | Rust linker, Unreal plugin | `vswhere -all` |
| Node.js | Tauri front-end (`apps/studio`, from M3) | `node --version` |
| Unreal Engine 5.8 | `unreal/OFAST` plugin (from M2) | Epic Games Launcher |
| Counter-Strike 2 | local test data and ground truth | Steam |

## Everyday commands

```bash
cargo fmt --all                     # format
cargo clippy --all-targets          # lint
cargo test                          # unit tests on synthetic fixtures (core and CLI)
cargo test --workspace              # the same, with the Studio's Rust side (what CI runs; needs WebKitGTK on Linux)
cargo test --features game-data     # extra tests that read YOUR local CS2 install
cargo doc --no-deps --open          # browse the API docs
python -m unittest discover -s tools/unreal/tests   # the Unreal scripts' own arithmetic, outside Unreal (CI runs it)
```

The Unreal scripts (`tools/unreal/*.py`) only run inside the editor; what they compute without calling Unreal is
tested in `tools/unreal/tests`, where a stand-in replaces Unreal's `unreal` module (so far: the thinning of keys,
`replay_cameras.reduce_keys`).

`game-data` tests find CS2 automatically through Steam's library list (`libraryfolders.vdf`). Override with the
`OFAST_CS2_DIR` environment variable (the folder that contains `game\csgo\pak01_dir.vpk`). Add `--release` when
running them: they read whole VPK archives and 200 MB demos.

| Variable | Used by | Meaning |
|---|---|---|
| `OFAST_CS2_DIR` | all `game-data` tests, the Studio | CS2 root folder, if Steam's library list does not lead to it |
| `OFAST_UE_DIR` | the Studio | Unreal Engine 5.8's folder, if the Epic Games Launcher did not install it |
| `OFAST_TEST_DEMO` | `tests/cs2_demo.rs` | demo to test with; default: the newest `.dem` in `game\csgo\replays` (download a match in CS2's Watch tab to get one) |
| `OFAST_ORACLE_PYTHON` | `tests/cs2_demo.rs` | Python with demoparser2 installed (see below); default: `python` on the PATH; skipped if neither has it |
| `OFAST_RECIPE` | the players' export (`ofast export-demo --players`, `tests/cs2_demo.rs`) | `0`: OFAST's re-decided poses only, not CS2's own from the demo's pose recipes (the default) |

## Test data rules

- **Never commit Valve content** — no `.vpk`, `_c` resources, demos or exports. `.gitignore` blocks the common ones.
- Local-only files (reference demos, oracle outputs, screenshots) go in `test-data/` at the repo root, which is ignored.
- CI tests use **synthetic fixtures**: small files our own tests build in memory, byte by byte, following the
  documented format. This also proves the docs in `docs/formats/` are complete.

## Oracles

Each reader is checked against a reference tool on the same input. Differences must be explained (in the format doc)
or fixed.

| Reader | Oracle |
|---|---|
| VPK | ValvePak / Source 2 Viewer CLI file listing |
| KV3 / resources | Source 2 Viewer CLI decompiled text |
| Demos | demoparser2 per-tick output, through `tools/oracle/demoparser2_oracle.py` |

Setting up the demo oracle once (in any folder outside the repository — it is a test tool, not a dependency;
on Linux/macOS the interpreter is `oracle-venv/bin/python`):

```bash
python -m venv oracle-venv
oracle-venv/Scripts/python -m pip install demoparser2 pandas
```

Then set `OFAST_ORACLE_PYTHON` to `oracle-venv/Scripts/python` (full path) and run
`cargo test --release --features game-data --test cs2_demo -- --nocapture`. The test prints how many rows matched
and the largest differences.

Developer tools for poking at demos: `cargo run --release --example demo_inspect -- <demo> [rounds | fields <Class>…]`
and `cargo run --release --example demo_round -- <demo> <round> > round.csv`.

### A demo round in Unreal

```bash
cargo run --release -p ofast-cli -- demo-rounds <demo.dem>
cargo run --release -p ofast-cli -- export-demo <demo.dem> --round 2 --out test-data/exports/demos
powershell -File tools/unreal/run_ue.ps1 -Script tools/unreal/import_demo.py -Replay test-data/exports/demos/<demo>_r2.ofast-replay.json -Shot test-data/shots
```

The map must be imported first (below). `import_demo.py` builds `/Game/OFAST/Replays/<demo>_r<round>` in the map's
level: player proxies in team colours, a first-person camera per player, the round's cameras and cuts from
`<demo>_r<round>.cameras.json` (`export-demo` writes it: `--shots TICK:KIND,…`, `--smooth`, `--hlae`), kill markers —
see [replay.md](formats/replay.md) and [cameras.md](formats/cameras.md). `-Shot` adds verification screenshots
(killer's view before the first kills, each shot camera). `import_cameras.py -Cameras <file>` changes the cameras of
a round already built.

To shoot a round already built without importing it again, `tools/unreal/shoot_sequence.py` (`-Sequence
/Game/OFAST/Replays/<demo>_r<round>`): `-Ticks` through the cut camera, `-PovShots "tick:name"` through a player's
eyes, `-ViewShots "tick:x:y:z:pitch:yaw"` from where `tools/cs2/free_cam.py` put CS2's camera, `-Hide "T Wicadia"`
to hide actors by label (a body lying over what the view looks at).

The Studio's "Send to Unreal" runs the same steps without a terminal (`apps/studio/src-tauri/src/unreal.rs`): the
round and its players exported into the app's data folder, the map exported and imported the first time
(`import_map.py` without `OFAST_SHOT`: no screenshots, the editor quits once the level is saved), then
`import_demo.py`. Both run with `-nullrhi`: nothing is drawn, so Unreal takes no GPU memory (with a renderer, a
12 GB card ran out while `import_demo.py` built a round's smoke volumes: 23 GB asked of an 8.4 GB budget; and while
it imported the looks, until the thumbnails' virtual shadow maps were turned off for that step, 2026-10-29: round 17
now peaks at 10.8 GB of 11). "Update
cameras" exports the round's cameras again and runs `import_cameras.py` (`OFAST_CAMERAS`). "Open in Unreal" starts
the editor with `tools/unreal/open_sequence.py` (`OFAST_LEVEL`, `OFAST_SEQUENCE`).

Renders (M9, [decision 023](decisions/023-render-presets.md), [render.md](formats/render.md)):

```bash
powershell -File tools/unreal/run_ue.ps1 -Script tools/unreal/render_round.py -Sequence /Game/OFAST/Replays/<demo>_r17 -Preset final -Ticks 153320,153391 -Shot test-data/renders
```

`-Preset` is `preview`, `final` or `4k`; `-Ticks` the demo ticks to render (the end left out; the whole round
without); `-Fps` the frames a second (60 without; 10 to 1000, the folder then ends in `_<fps>fps` before the
ticks); frames go to `<-Shot>/<demo>_r17_final_153320-153391/`. From Git Bash, prefix `MSYS_NO_PATHCONV=1` (it
rewrites `/Game/...` arguments into Windows paths). The editor renders with a renderer (not `-nullrhi`) and opens
Movie Render Queue's progress window; it quits once the frames are written. The Studio's "Render" runs the same
script into `Videos\OFAST`.

CS2 capture (M8, `apps/capture`, [README](../apps/capture/README.md)): `cargo build -p ofast-capture --release`,
start CS2 through Steam with `-insecure` (check its command line: `Get-CimInstance Win32_Process -Filter
"name='cs2.exe'"`), then `target/release/ofast-attach.exe`; the DLL logs to `%LOCALAPPDATA%\OFAST\capture.log` and
reads commands from `%LOCALAPPDATA%\OFAST\capture\command.txt`. Attaching again needs a fresh CS2.

Developer tools for game files: `cargo run --release --example resource_dump -- find <text>` lists archive paths,
`cargo run --release --example resource_dump -- <path>_c` dumps a compiled file's blocks (KV3 as text), and
`cargo run --release --example kv3_inspect -- <path>_c` prints raw KV3 headers.

### After a CS2 update

A CS2 patch can change what OFAST reads without warning (1.41.9.3, 2026-10-28, renamed the world models' animation
graph's top state machine: first person lost its weapons). The Studio shows the installed version
(`game/csgo/steam.inf`: `PatchVersion`, `ClientVersion`) in green when it is in `CHECKED_VERSIONS`
(`crates/ofast-core/src/game.rs`), in orange otherwise. After each patch:

1. `cargo test --release -p ofast-core --features game-data`.
2. Export the reference round again (`export-demo … --round 17`) and compare its log with the last one: the
   `check:` lines (`check: pose recipes`: 149 clips, 37382 player-ticks) and the warnings ("not in the animation
   graph", "left unpainted").
3. `cargo run --release -p ofast-core --example paint_census`: a paint style or feature value not seen before, or a
   kit that no longer reads, is a new skin feature to port.
4. Import the round into Unreal (`import_demo.py -Shot`) and compare the shots with the last ones.
5. **Record a demo on the new build and export it.** The steps above replay demos recorded before the patch, which
   keep the old build's format: they pass whatever the patch did to how demos are written. With CS2 offline and
   nobody playing (`steam.exe -applaunch 730 -insecure -novid -console -netconport 2121 +map de_dust2`),
   `python tools/cs2/record_bots.py` records two rounds of bots as `game/csgo/ofast_bots.dem`; then
   `export-demo --round 1 --players` on it: no error, no warning, `check: pose recipes` with CS2's pose on nearly
   every living player-tick (98 % on 1.41.9.7), `check: hitboxes` with most hits on a posed body. Compare
   `cargo run --release -p ofast-core --example demo_inspect -- <demo> encoders` with the last check's
   (`test-data/cs2-updates/<build>/encoders.txt`): a new encoder name stops the reader with an error by itself, a
   known one on new types is worth a look.
6. **When the patch changed a map of the Premier pool** (Valve's notes, or a `maps/<map>.vpk` written that day):
   `ofast export-map <map>`, which must end without a new warning, and
   `cargo run --release -p ofast-core --example shader_census -- <maps…>` compared with the last check's
   (`test-data/cs2-updates/<build>/shaders.txt`). A shader OFAST has not met is exported as a plain surface with
   its colour texture, without a warning: CS2 1.42.0.2 (2026-12-16) gave de_inferno a sky occluder
   (`sky_occluder.vfx`, a tool surface CS2 draws as sky), which came out as the editor's purple
   "OCCLUDE TO SKYBOX" sign above the roofs ([material.md](formats/material.md#other-rules)).
7. Add the build to `CHECKED_VERSIONS` (newest first), with the fixes if something broke.

CS2 1.41.9.7 (2026-11-11) was marked checked on steps 1 – 4 alone and was not: its demos store one-byte fields
with a new encoder, `fixed8` ([demo.md](formats/demo.md#field-decoders)), which OFAST 1.0.12 and earlier read as the
varint they had been, into garbage from the first byte of 128 or more ("entity index … out of range", "element 2 of
an array with 2 elements"), and stamp their pose recipes 65539 instead of 3. Fixed in 1.0.13, five days late:
hence step 5.

## Exporting and checking in Unreal

```bash
cargo run --release -p ofast-cli -- export-model weapons/models/ak47/weapon_rif_ak47.vmdl_c --out test-data/exports/ak47
powershell -File tools/unreal/run_shot.ps1 -Gltf test-data/exports/ak47/weapon_rif_ak47.gltf -Shot test-data/shots/ak47.png -Name ak47
```

`run_shot.ps1` opens the sandbox project `unreal/Sandbox/OFASTSandbox.uproject` in UE 5.8, imports the glTF through
Interchange, builds a small level (sky, sun, floor, camera) and writes a 1920×1080 screenshot, then closes the editor
(`tools/unreal/import_and_shot.py`). The first run on a machine compiles shaders and is slow; later runs take under a
minute. Imported content in `unreal/Sandbox/Content/` is ignored by git (it comes from Valve files).

### Whole maps

```bash
cargo run --release -p ofast-cli -- export-map de_mirage --out test-data/exports/de_mirage
powershell -File tools/unreal/run_ue.ps1 -Script tools/unreal/import_map.py -Gltf test-data/exports/de_mirage/de_mirage.gltf -Shot test-data/shots -Name de_mirage [-Views tools/compare/views/de_mirage.json]
```

`export-map` also loads the map's 3D skybox (its own archive under `game/csgo/maps/prefabs/`) and writes the sky as
`<map>_sky.hdr` and CS2's colour-correction table as `<map>_lut.png`. Re-exporting into the same folder is the normal way to update a map: the exporter owns
`<out>/textures/`, writes each distinct image once and deletes the PNGs no `.gltf` in `<out>` uses any more (see
"Texture files" in `crates/ofast-core/src/export/gltf.rs`; de_inferno went from 13 GB to 3.3 GB). Placement tints that
recolour only part of a surface (environment materials, props with a tint mask) are applied by Unreal's materials, not
baked; `--bake-model-tints` bakes them into the colour textures for other glTF readers such as Blender
([material.md](formats/material.md#model-tint)). `import_map.py` imports the glTF as a scene (one actor per placement), swaps two-layer materials for
the layer-blend and height-blend materials, environment materials for OFAST's environment material and tinted props with
a tint mask for OFAST's tint-mask material, Mod2x overlays (grime, scuffs) for a Modulate material that multiplies what
lies under them ([material.md](formats/material.md#static-overlay-blend-modes-and-mod2x)), puts translucent overlays (road
paint, signs) and `csgo_complex` decals on as mesh decals so they are lit with the surface under them
([material.md](formats/material.md#translucent-overlays-mesh-decals)), lights the other translucent surfaces (glass, fence
cards) per pixel ([material.md](formats/material.md#other-translucent-surfaces-lit-per-pixel)),
hides CS2's light blockers and adds invisible shadow copies of single-sided world geometry
(so sunlight cannot leak through walls; see [lighting.md](formats/lighting.md#shadows-from-the-back-of-walls)), replaces the template's sky, fog and lights with CS2's (sun, sky sphere + Sky Light from
the HDR, local lights from the manifest, fixed exposure — see [lighting.md](formats/lighting.md)), saves everything
under `/Game/OFAST/<map>` and writes screenshots from the first CT spawn, the first T spawn, the optional `-Views`
spots (CS2 `setpos`/`setang` values in a JSON list) and above the map. It never saves an engine level.

Re-running `import_map.py` after a re-export always gives what a first import of the current glTF gives: before the
scene import it deletes the Interchange assets under `/Game/OFAST/<map>/<map>` that came from another version of the
glTF (material instances), from a PNG that changed or is no longer used (textures), and the import record
`SceneImport_<map>`, and Interchange makes them again. Interchange's own re-import keeps existing material instances
as they were (de_inferno kept 739 of 922 from older exports); see
[decision 006](decisions/006-reimport-rebuilds-stale-interchange-assets.md). Without a re-export nothing is rebuilt
(1–4 s to check; de_mirage's scene import 9–11 s). Assets edited by hand in that folder are not kept. OFAST's own
instances (`/Game/OFAST/<map>/Blend` and `Skybox`) are rewritten where they differ, their textures are imported again
when the PNG changed, and what the current glTF no longer uses is deleted at the end of the run.
`tools/unreal/probe_materials.py` checks the result (table below).

`-Style realistic` lights the same map physically instead (Unreal sky, 100 000 lux sun, real-world candela, auto
exposure, filmic tone curve) in its own level `<map>_realistic`; see the styles table in
[lighting.md](formats/lighting.md#import-styles). `import_demo.py -Style realistic` builds a round in that level, its
players' eyes with depth of field (the Studio's look **Realistic**).

The sandbox needs **DirectX 12 + Shader Model 6** for Nanite (set in `unreal/Sandbox/Config/DefaultEngine.ini`);
switching it on recompiles all shaders once (long).

The same file sets `r.MotionBlur.HalfResInput=0`. Without it, Unreal 5.8 closes the editor as soon as a camera is
selected in an imported map ("Assertion failed: Texture->Desc.NumMips == 1", RenderGraphValidation.cpp):
- With motion blur on, TSR gives its output a second, half-resolution mip for the blur.
- The preview of a selected camera has motion blur on, but skips the blur on its first frame: locking the preview to
  the camera is a camera cut. So the two-mip image goes on to tone mapping.
- OFAST's CS2 tone curve replaces Unreal's tonemapper with a post-process material, and such a material's output
  copies its input's layout, mips included. Unreal's own tonemapper makes a fresh one-mip image.
- The selection outline copies that layout for its depth buffer, which may have only one mip.

With the setting, motion blur reads the full-resolution image and still works. Long streaks, which used to be sampled
from the half-resolution mip, are a little noisier on fast flicks. Reproduced and checked by selecting a POV camera,
with and without the flashed view, during a `shoot_views.py` run (`-Try` with a `"script"` calling
`EditorActorSubsystem.set_selected_level_actors`).

### Comparing with CS2

1. Start CS2 with `-insecure` (`steam.exe -applaunch 730 -insecure -novid -console +map de_mirage`), open the console
   (check which key is bound to `toggleconsole` in `Steam/userdata/<id>/730/local/cfg/cs2_user_keys_0_slot0.vcfg`).
   When driving it by script: the console takes Enter only as a held key, and the console window closes with its X.
2. `sv_cheats 1; bot_kick; mp_warmup_end; mp_ignore_round_win_conditions 1; noclip; cl_drawhud 0;
   r_drawviewmodel 0`, then `setpos <origin_source> ; setang <angles>` from the manifest's spawn and `getpos` to check
   (the eye is 64 units above the origin). Keyboard movement does not reach the game by script: move with `setpos`.
   Faster: copy `tools/cs2/cfg/*.cfg` (the setup line, and each spawn view as `ofast_v_<map>_<team>.cfg`) into
   `game/csgo/cfg/` and `exec` them. `mp_warmup_end` restarts the round a few seconds later and respawns the player at a random spawn,
   and the view drifts once the console closes: bind a key to the view (`bind F8 "exec ofast_v_…"`, `unbind F8`
   afterwards), press it right before the screenshot, and check `getpos`. After `map` from the main menu the player
   has no team: `jointeam 3; mp_restartgame 1`.
3. Screenshot (CS2's own captures repeat to within 0.1 %). CS2 has no `jpeg`/`screenshot` console command; Steam's
   F12 overlay capture saves the full game frame to `Steam/userdata/<id>/760/remote/730/screenshots/`, unaffected
   by windows over the game (a desktop screenshot of the same frame agreed within 3 %). Lock the exposure for
   comparisons (`mat_tonemap_force_scale`, see [lighting.md](formats/lighting.md)). Views can be several keys at once
   (`bind F6 "exec ofast_v_<map>_<view>"`, …; restore the user's binds afterwards). Then compare:
   `python tools/compare/compare_shots.py <cs2.jpg> <unreal.png> <out.png>` (CS2 on top, Unreal below, per-cell
   brightness ratios) and, for exposure, `python tools/compare/sky_exposure.py <map>_sky.hdr <shot> <yaw> <pitch>
   x,y …` on pure-sky pixels (linear maps; on Hable maps the curve and colour table come first, see
   [lighting.md](formats/lighting.md#exposure-and-tone-mapping--post_processing_volume--vpost)). To check or fit the
   tone rule itself (exposure, curve, colour table), use `tools/compare/tone_fit.py` (debug tools below).
4. Albedo: CS2's `mat_fullbright 1` shows the albedo × 1 whatever the locked exposure and tone curve (on de_mirage and
   de_inferno more than the lit shader uses: [lighting.md](formats/lighting.md#exposure-and-tone-mapping--post_processing_volume--vpost));
   the matching Unreal render is `shoot_views.py -Try` with `{"console": ["ShowFlag.Lighting 0", "ShowFlag.Specular
   0"]}` (as a .json file), which runs at exposure 1 but through OFAST's tone mapper. `ShowFlag.Lighting 0` alone adds
   0.45 × the specular colour to the base colour.

While CS2 runs, do not start it again (a second `cs2.exe` only shows "Only one instance of the game can be running"
and keeps the game from getting focus); leave it in the main menu before long Unreal runs, which it slows down.

**Without the keyboard** (by script, or when another window holds the focus): start CS2 with `-netconport 2121`
and send console commands over that local port, `python tools/cs2/netcon.py [--wait=s] "<command>" …` (it prints
the console's output: `getpos`, "Demo paused at … demo tick N"). In demo playback `spec_mode 3` is the chase camera
(it follows the spectated player's eye angles) and `spec_mode 4` the free camera, which `python tools/cs2/free_cam.py
x y z pitch yaw` flies to any point (`spec_goto` alone only turns it); it stays there across seeks. Seek as usual
(paused `demo_gototick N−64`, then `demo_step_tick 64`), then capture the frame with
`powershell -NoProfile -File tools/cs2/grab_window.ps1 -Out <frame.png>`: CS2's own 2560 × 1440 picture, windows
over it left out. The demo bar shows the tick drawn, two before the paused tick the console reports.

Many views at once ([checks.md](checks.md)): `python tools/cs2/make_view_cfgs.py <map> <exposure> [views]` writes
`ofast_v_<map>_<view>.cfg` for every view of `tools/compare/views/<map>.json` and a tour, `ofast_tour_<map>.cfg`, that
locks the exposure and binds **F8** to the next view and **F9** to the current one. In CS2: `exec ofast_setup`,
`exec ofast_tour_<map>`, close the console, then per view F8, a moment for the picture to settle, F9, Steam's F12
(the console echoes `OFAST view n/N <name>`); `unbind F8; unbind F9` at the end. A changed map keeps `noclip` on
after the round restart, so check its state (`noclip` prints it) instead of running the setup twice. Rename the
captures to `cs2_<map>_<view>.jpg` in capture order and compare them all with
`python tools/compare/compare_views.py --cs2-gamma <r_fullscreen_gamma> <cs2 dir> <unreal dir> <out dir> <map>…`.
`--cs2-gamma` undoes CS2's brightness setting (`r_fullscreen_gamma` in Steam's
`userdata/<id>/730/local/cfg/cs2_machine_convars.vcfg`, default 2.2; this machine's is 2.013074), which CS2 applies
to the whole picture as shown ^ (gamma / 2.2): references taken at 2.013 show CS2's darks about 13 % too bright.

### Debug tools for maps

| Tool | What it answers |
|---|---|
| `cargo run --release --example map_raycast -- de_mirage ct0 "x,y;x,y"` (or a view `"x,y,z,pitch,yaw"` from CS2's setpos/setang) | which model/material OFAST's geometry has under a screenshot pixel, and where (Source units). A view placed at that point, with z − 64 and the angles toward the sun, shows what shades it. Looking straight down (pitch 89.99) from a guessed spot gives the floor height for a new view's `setpos`; `map_entities -- <map> env_cs_place point_devshot_camera` gives the map's named places and Valve's own screenshot cameras to start from |
| `tools/unreal/shoot_views.py` (`-Name <map>` or `<map>_realistic`, `-Only ct0,palace`, `-Views tools/compare/views/<map>.json`, `-Try what-if.json`) | re-shoots the import's saved cameras without importing again (~1 min), plus cameras for a `-Views` file (added for that run only, so new viewpoints can be tried without an import), optionally with what-if settings (not saved; pass them as a .json file — PowerShell strips the quotes of inline JSON): light properties, `sun_rotation`, `meshes` (component properties), `blockers` (light blockers only), `proxies` (shadow proxies only; in these three groups `"visible"` and `"material"` work too), `post`, `console` (commands such as `ShowFlag.Lighting 0` for a base-colour render to compare with CS2's `mat_fullbright 1`), `materials` (properties of material assets, recompiled in memory, e.g. a master's `translucency_lighting_mode`), `script` (a Python file run last, for a what-if the groups cannot express, such as a test material put on some slots) — see the script's docstring. A changed `cast_shadow` alone did not reach the renderer in one test; change `visible` with it |
| `python tools/compare/light_factor.py --albedo <base colour.png> --mask-from <a.png> <b.png> [--box l,t,r,b] [--cs2 <cs2.jpg>] label=<render.png> …` | whether a translucent surface (decal, sign, fence card) gets the same light as the opaque surface around it: its pixels are where renders a and b differ (e.g. before / after a `-Try` material change), the ground is the rest of the box; prints each render's light factor (lit / base colour) of both and their ratio (1.00 = lit alike, as CS2 lights a decal), and the luminance ratio, also in CS2's shot |
| `python tools/compare/overlay_contrast.py --box l,t,r,b <cs2.jpg> <unreal.png> [--albedo 237,179,63] [--crop out.png]` | how strong a coloured overlay (road paint) is against the ground beside it in each shot: paint and ground colour and their linear luminance ratio, in which the light cancels out; with `--albedo`, the effective opacity from base-colour shots (CS2 `mat_fullbright 1`, Unreal `ShowFlag.Lighting 0`) |
| `python tools/compare/mark_contrast.py --box l,t,r,b <cs2.jpg> <unreal.png> [--share 0.05] [--bright] [--crop out.png]` | the same for grey marks (Mod2x grime, floor arrows, tyre marks): the darkest (`--bright`: brightest) share of the box against its median, linear luminance |
| `run_ue.ps1 … import_map.py … -Disable sun,sky,local,bounce` | diagnostic renders without some light sources, to see what lights a spot (the level keeps that lighting until the next normal import) |
| `python tools/compare/tone_fit.py <command> -m test-data/exports/<map> …` | whether CS2's shots follow OFAST's tone rule ([lighting.md](formats/lighting.md#exposure-and-tone-mapping--post_processing_volume--vpost)): every command inverts shots through a rule (the map's `<map>_lut.png` table, sRGB, the manifest's `post.tonemap` curve) back to exposure × scene. `pair <hi> <e> <lo> <e>`: the white from an exposure pair of one CS2 view (also without the table, to test whether it applies); `sky --view <cfg> --unreal <png> <shot> <e> … [--fit]`: k from sky pixels of known radiance; `lit <shot> <e> <png>`: k × CS2 scene / Unreal scene per cell; `light <shot> <e> <fullbright> <png> <unlit png>`: lit ÷ albedo in both engines; `simulate <png> <out> [--compare <shot>]`: an Unreal shot re-toned to another rule; `table`: the colour table. `--rule` / `--ue-rule` change OFAST's rule for CS2's / Unreal's shots (`table=0`, `table=1`, `k=3.4,white=6`, `curve=linear`); `--cs2-gamma 2.013074` reads this machine's references as CS2's default picture; `python tools/compare/tone_fit.py -h` has examples |
| `cargo run --release --example map_outliers -- de_mirage [classes]` | stretched geometry, dropped triangles, entity classes with models |
| `cargo run --release --example model_layout -- formats de_mirage` | vertex attribute formats used by a map |
| `cargo run --release --example map_entities -- de_mirage [classes…]` | entity classes with counts, or every key of the given classes |
| `cargo run --release --example map_blockers -- de_mirage [x,y,z radius]` | the map's light blockers (invisible "block light" meshes), optionally near a point |
| `cargo run --release --example sky_faces -- <cube .vtex_c> <out.png>` | the six faces of a cube map (sky), tone-mapped |
| `cargo run --release --example texture_png -- <.vtex_c> <out.png>` | a 2D texture's four channels as stored, and its stored average colour |
| `cargo run --release --example shader_census [maps…]` | which material shaders every map uses (all playable maps by default, ~20 s): what OFAST must handle to import any official map |
| `cargo run --release --example drawcall_tints -- de_nuke [maps…]` | which draw calls carry their own colour or opacity (Hammer's painted colour, e.g. de_nuke's yellow road paint), per placement kind, with each material's shader and tint as linear floats and sRGB bytes ([material.md](formats/material.md#draw-call-tint)) |
| `tools/unreal/probe_vertex_color.py` (`-Shot <png>`) | whether Unreal hands glTF vertex colours to materials linear or sRGB-encoded (linear) |
| `cargo run --release --example vpk_list -- <archive.vpk> [text]` | files inside any VPK (map, skybox) |
| `tools/unreal/probe_actors.py` (`OFAST_FILTER=<text>`, `@empty` or `@lights` + `OFAST_NEAR=x,y,z`) | imported actors, their meshes and materials, or lights (direction, units, radius) in Unreal |
| `tools/unreal/probe_materials.py` (`-Gltf test-data/exports -Name de_mirage,de_inferno`) | whether the Interchange material instances of imported maps match their current glTF (textures by image name, colour factors), textures no material uses any more, and which folder the mesh slots' materials come from (~20 s for five maps) |
| `tools/unreal/probe_axes.py` | how Unreal's glTF importer maps axes (see decision 003) |

## Rules we work by

1. **Comment and document a lot.** Every crate has `missing_docs` on. Every module opens with a doc comment that
   explains the format or system and where the knowledge came from. New formats get a page in `docs/formats/`.
2. **CI/CD.** Every push runs fmt, clippy (warnings are errors), tests and docs. Tagged versions publish releases.
3. **Screenshots check results.** Anything visual is verified with a screenshot: Unreal `HighResShot`, CS2
   `screenshot`, the Studio UI, and overlay/diff images from `tools/compare`.
4. **CS2 in `-insecure` for testing.** Offline and local demo playback only, never online. Used for ground truth
   (`getpos`, `cl_showpos`, `demo_gototick`) and, later, live dumps through ofast-capture.
5. **Revise at dead ends.** Spikes are time-boxed. A dead end gets a decision-log entry with the alternatives, and big
   pivots are agreed before they happen.
6. **Use agents.** Reference sources are researched in parallel before a reader is written; independent crates can be
   built in parallel; code is reviewed before merging.

## Releasing

1. Set the version in `Cargo.toml` (`[workspace.package]`), `apps/studio/src-tauri/tauri.conf.json`,
   `apps/studio/package.json` and the top of `apps/studio/package-lock.json`; the Studio's project template is set up
   again for users when it changes.
2. Write the notes as `docs/releases/<version>.md` (what changed, the CS2 build it was checked on), each paragraph
   and bullet on one line: GitHub's release page keeps line breaks. The updater shows them without the paragraph
   that starts with `**Download**`: keep anything else users must know out of it.
3. If the release changes how maps look in Unreal (the map export or `import_map.py`), count up `MAP_VERSION`
   (`apps/studio/src-tauri/src/unreal.rs`): the Studio imports a map only once per version, so without it maps already
   sent keep their old look. Say in the notes that the first round sent on each map imports it again.
4. Run the checks above, commit, then `git tag v<version>` and `git push origin v<version>`.

The release workflow (`.github/workflows/release.yml`) checks that the tag, the versions and the notes agree, builds
the Studio's setup program and the tools' zip on Windows, and publishes them as the GitHub release `v<version>`,
with `latest.json`, which installed Studios (1.0.3 on) read when they start to offer the update (Tauri's updater,
`apps/studio/src/UpdateBar.tsx`).

The setup program is signed for the updater with the repository secret `TAURI_SIGNING_PRIVATE_KEY`, a minisign key
without password made by `npx tauri signer generate` (2026-10-31); its public key is `plugins.updater.pubkey` in
`tauri.conf.json`, and the private key lives outside the repository (on the maintainer's machine:
`%USERPROFILE%\.tauri\ofast-updater.key`). Keep it: installed Studios accept only updates it signed, so with a new key
they would have to be updated by hand once more. A local `npm run tauri build` needs it too
(`TAURI_SIGNING_PRIVATE_KEY` set to the key file's text, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` empty), or
`--config '{"bundle":{"createUpdaterArtifacts":false}}'` to build an unsigned installer.
After a CS2 update that broke nothing ("After a CS2 update"), a patch release (1.0.1…) carries the new build in
`CHECKED_VERSIONS`, so installed Studios show green again.

## Decision log

Architecture choices and dead ends are recorded in [docs/decisions/](decisions/). Copy
[decisions/000-template.md](decisions/000-template.md) to start a new one.
