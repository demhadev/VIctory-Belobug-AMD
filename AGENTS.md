# Notes for coding agents (Codex, Claude, others)

This repository is a translation layer (Rust workspace) that runs an Xbox Series
title on Windows PC through D3D12. Work happens on branch
`claude/practical-feynman-nwssrz` (PR demhadev/VIctory-Belobug-AMD#1 against
`a-publier`). Read `README.md` and `docs/architecture.md` for the layout.

## Rules

- Never commit game files or anything made from them (dumps, extracted data,
  minidumps, disassembly of the game). `docs/asset-policy.md` and the
  pre-commit hook (`.githooks/`) enforce part of this.
- Reports from game runs live on the user's PC under `D:\VIctory\reports\`.
  Redact the Windows user name and PC name as `<user>` / `<pc>`.
- Don't send the user's personal details to outside services.
- Commit only to this branch. Don't open pull requests unless asked. No force
  pushes; fix mistakes with a new commit.
- Don't run `cargo fmt` on whole crates (the tree isn't fmt-clean): format only
  files you wrote (`rustfmt --edition 2024 <file>`).

## Checks (from Linux, cross-compiling to Windows)

```bash
cargo clippy --workspace --all-targets --all-features --locked --target x86_64-pc-windows-msvc -- -D warnings
cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-msvc -- -D warnings
```

Both must pass. Cross-compiling needs llvm-ml / clang-cl via cargo `[env]` in
`~/.cargo/config.toml`. Most tests only run on Windows; the user's PC runs them.

## The user's PC

- Ryzen 5 9600X (SMT now on: 12 logical processors), 32 GB RAM, RX 6800 XT
  (RDNA 2, driver 32.0.21045.29003), plus the CPU's integrated Radeon (not used).
- Game dump at `<game folder>\game_scarlett_master.exe` (build 1.0.2.1,
  BLAKE3 b99f876b74d4a77f…). The repo is checked out on the user's PC.
- Converted image: `%LOCALAPPDATA%\victory\cache\images\victory-image-b99f876b74d4a77f.dll`,
  base 0x140000000, RVA = address − 0x140000000. Static analysis uses
  `dumpbin /disasm /range:` on that DLL (on the user's PC only).

## Workflow

The agent here has no GPU and no game. Each game run is done on the user's PC
by a local agent session that gets a "TEST TO RUN" text. Write those as a fenced
`text` block with: what to pull and build, the exact `scripts\play.ps1` line or
`-More @{...}` settings, what to write where, and exactly what to report.

- Build: `cargo build --locked --profile diag -p victory --features diagnostics`.
- `scripts\play.ps1` drops inherited `VICTORY_*` variables: pass every setting
  through `-More @{ ... }`.
- `VICTORY_KEYS='8:Enter'` presses Enter at the PLAYER (A) prompt; use it in
  every run (an earlier press is lost).
- Usual run: launch, start the story, close 3 minutes after launch (force-stop
  if the process stays).
- The user's standard line (scan24 run A):
  `scripts\play.ps1 -Exe '<game folder>\game_scarlett_master.exe' -Console series-s -More @{ VICTORY_KEYS='8:Enter'; VICTORY_PATCH='5267747:0F84AE050000:0F8432050000'; VICTORY_D3D12_DRED='light' }`
- Run only one game at a time: the runs share the GPU, so a reset in one
  would end them all.

## Diagnostics added on this branch (crates/victory-loader, diagnostics builds)

- `VICTORY_PEEK='<rva>[><off>...]:<bytes>;...'` logs title memory every `VICTORY_PEEK_MS`.
- `VICTORY_BREAK='rva,...'` sets int3 breakpoints. Each hit logs its stack and rcx/rdx/r8/r9.
- `VICTORY_WATCH='<peek expr>'` sets a hardware write watch (debug registers). It missed early writes twice; prefer the next one.
- `VICTORY_LOCK_CALLS='<slot>><off>@+<rva>:<len>,-<rva>:<len>'` hooks the lock and unlock functions with trampolines. Per thread it logs takes and releases, with the last take's stack.
- `VICTORY_PATCH='rva:was:now'` patches the title's code, checked against the original bytes (all builds).
- `VICTORY_TITLE_AFFINITY=all|spread` controls the title's `SetThreadGroupAffinity` masks (`crates/victory-hle/src/modules/kernel.rs`). Each mask is logged once.
- A failed DirectStorage read's warning now names the file (`file=`).
- Also present: timeline wait/semaphore tracking (`VICTORY_TIMELINE`), `VICTORY_STACKS=<secs>` thread dumps, and the placement census (memory by kind).

## What has been found (in order)

1. The PLAYER (A) idle `int3` at frame 82 is the title's idle timeout; pressing Enter avoids it.
2. The dump was incomplete: 12 files had 16 MiB zero-filled holes, which caused DirectStorage zlib failures and "COULDN'T LOAD". The user replaced them; a zero-run scan (scan13 script) confirmed them clean.
3. The story loading hang is a bug in the title's audio mixer.
   - Function 0x145267720 takes the lock at `this+0`, where `this` is object+0x3CED0.
   - If no audio output is registered yet (`[this+0x52C]==0`), it returns at 0x145267CFB without unlocking.
   - On PC the output registers later than on the console, so the mixer thread blocks and loading waits forever.
   - Fixed by `VICTORY_PATCH=5267747:0F84AE050000:0F8432050000`, which sends that branch to the exit that unlocks (0x145267C7F).
   - Possible follow-up: build this patch in, or make the audio output register earlier.
4. With the patch, the story reaches its first cutscene ("VICE CITY, TWO YEARS AGO", music plays). About 40 s after launch, as the heavy scene starts (about 3,300 draws per frame), the GPU is lost: DXGI 0x887A0005, reason 0x887A0007.
   - Not the cause: SMT, Radeon Software features, `-Rdna2` / BAR, list-pool idling, or RAM (5 GB stayed free).
   - A 10 s TdrDelay didn't help.
   - Windows' live dump: VIDEO_ENGINE_TIMEOUT_DETECTED (0x141), amdkmdag.sys, a real engine timeout. It doesn't say which engine.
   - GPU-based validation and WARP both run too slowly to reach the scene; the title's own watchdog ends them at +0x23cf683.

## Next step (after scan27)

scan27 raised the limits by mistake. Without the switch the limits are already
per stage: 128 for pixel, 256 for mesh and vertex, 4,096 for compute (see
`count_iteration` in `crates/victory-shader/src/emit/lower.rs`). Any value
given applies to every stage. The comment there says the original developer
hit this same loss in the opening cutscene ("lost the card 14-25 frames in, in
a minimap or shadow mesh draw; with every loop cut at 64 it ran 90 frames...
once shaders stop reading data that is not there yet"). In scan27 frames went
from 41 ms to 260 ms and 1,175 ms (634, then 4,032 draws) just before the loss.

Hypothesis after scan27: shaders read buffer data that hasn't reached the card yet,
so loops get garbage counts and run until the GPU times out.

1. **Done in `host/place.rs`.** The title's buffer copies are done in place
   (`VICTORY_COPIES_IN_PLACE`), which left the destination in COPY_DEST for the
   rest of the submission. A COPY_DEST→COMMON barrier now follows each placed
   copy (`VICTORY_PLACED_COMMON=0` turns it off). Still to confirm with a
   debug-layer run that id 538 is gone. If it isn't, the notes below say where else to look.
   **Earlier notes:** The COPY_DEST bug (debug layer id 538): card-side
   copies "title buffer … on the card" are bound as root SRVs in the same
   ExecuteCommandLists batch that copied into them, with no barrier. That is
   exactly "data not there yet". See `shadow.rs` around line 5372 (`card_for`, the
   `Card` struct, `send_up` and `take_dirty`), `host/card_steps.rs` (line ~1279 has
   the COPY_DEST→COMMON transition one path uses) and the `CopyBufferRegion` call
   sites in `host.rs`. Add the missing transition after every copy into a card
   buffer. Check that a debug-layer run (`VICTORY_D3D12_DEBUG=1`) shows no id 538.
2. **Then a game run, two runs:**
   - A: the fixed build with default limits.
   - B: the fixed build with `VICTORY_SHADER_LOOP_LIMIT='64'`.

   Report for each: whether the GPU is lost, fps, ms per frame and draws per
   frame every 2 s after the title card, and how far the cutscene gets.
3. If it is still lost, find the draw. The developer's note points at a
   minimap or shadow mesh draw. Bisect the pipelines made in the last seconds
   before the loss with `VICTORY_SKIP_PIPELINES=<hash,...>`, then find which
   buffer that shader reads too early.

**After scan28.** The barrier fix cleared id 538, but the GPU is still lost.
The debug layer now shows two other errors, both from compute passes in the cutscene:
- **646:** a UAV descriptor in an SRV table.
- **1419:** a root signature whose flags index the sampler heap directly, set
  before any sampler heap is bound.

646 comes from the layer's own lighting stand-in, `crates/victory-gpu/src/ambient.rs`.
It is on by default: `play.ps1` sets `VICTORY_AMBIENT=0.8`. For the `Radiance` and
`Air` roles, `draw.rs::ambient` passes the image's UAV as `depth`, and that is bound
in `DescriptorTable(SRV(t0))`. The next test is a run with `VICTORY_AMBIENT='0'`.
If the GPU is then not lost:
- give those roles a real SRV (or a null SRV) for t0, or mark the range
  `DESCRIPTORS_VOLATILE` if their shaders never read t0;
- see whether 1419 comes from restoring a title root signature after the ambient pass.

**Merged after scan30** (branches made by Codex, merged into this branch):
- `codex/sampler-heap`: every draw and dispatch binds both a view heap and a
  sampler heap, using one-slot fallback heaps where the title set none (for 1419).
- `codex/ambient-srv`: the ambient pass's t0 table is `DESCRIPTORS_VOLATILE`
  (for 646).
- `codex/mixer-fix`: the mixer patch is built in, on by default
  (`VICTORY_MIXER_FIX=0` turns it off); `VICTORY_PATCH` is no longer needed for it.

`b687ed1` adds bisection selectors: `VICTORY_SKIP_FROM_FRAME`,
`VICTORY_SKIP_STAGES` and `VICTORY_SKIP_HASH_BITS` (see `pipeline.rs`, `SkipBy`).

**State after scan34.** With the merged fixes, debug ids 538, 646 and
1419 are all 0. The GPU is still lost (0x887A0005/0x887A0007) when the opening
cutscene's heavy scene starts.
- **scan31:** with `VICTORY_SKIP_FROM_FRAME=900` the title drew only 1 draw per
  frame and the GPU was still lost. So the hang is NOT in the title's shaders.
  Look at the layer's own GPU work (copies, card steps, hashing, relay,
  uploads) or at the driver.
- **scan32/33:** `VICTORY_UPLOAD_AHEAD=0`, `VICTORY_RELAY_COPY=0`,
  `VICTORY_JOIN_PARTS=1`, `VICTORY_LAND_ECHO=0` and `VICTORY_UNDER_WIDE=0` don't help.
  `-Safe` lasts longer (67 and 141 s) and plays the cutscene, credits included.
  `VICTORY_THIN=0` alone lasts longer too (62 and 70 s). Every run is still lost,
  so THIN only shifts the timing.
- **scan34:** the monitor is on the RX 6800 XT. Disabling the integrated GPU
  (Device Manager) didn't help. **The user must re-enable "AMD Radeon(TM)
  Graphics" in Device Manager.**
- At every loss "nothing of ours was running on the card", the DRED breadcrumbs
  are empty, and the debug layer says another device context hung. Windows'
  live dump: 0x141 VIDEO_ENGINE_TIMEOUT, amdkmdag.sys.

Next candidates, in order:
1. **The driver.** Try another AMD driver version: the current one is
   32.0.21045.29003 (2026-11-17). Do a clean swap with AMD's installer
   "factory reset" or AMD Cleanup Utility, and only with the user's OK.
2. **The layer's own main-queue passes** (card steps / `VICTORY_CARD_STEPS`,
   card hashing, relay `VICTORY_RELAY`, `VICTORY_CARD_AWAKE`, `VICTORY_WIDE_BACK`,
   `VICTORY_INDIRECT_*`; see play.ps1's defaults). Turn them off one at a time
   on top of `-Safe`.
3. Look at the converted-image 10 s stall seen in scan34 run A (rare).

**State after scan35.** Two Series S `-Safe` runs with only
`VICTORY_CARD_STEPS=0` added reached the opening cutscene and were still rendering
at 180.16 s (11 fps, 91.3 ms) and 180.19 s (14 fps, 69.9 ms) from launcher
invocation. The first then logged the same device loss (exit `0x887A0005`,
reason `0x887A0007`) at 183.32 s during the shutdown interval. The timing of the
close request relative to the loss is unknown. The second had no removal in its
log before the harness stopped it. Both runs kept ChatGPT open with permission,
had WhatsApp closed, and used WARN logging. The integrated GPU was disabled as
in scan34. Local report: `D:\VIctory\reports\scan35\REPORT.md`.

Disabling card steps is a candidate. The pair reached the three-minute test
window, and one still logged removal. The remaining single-switch pairs and
a matching `-Safe` control can help distinguish a more stable configuration
from another shift in loss timing.

**State after scan43.** The rest of the `-Safe` sweep used the same
Series S diagnostics binary and WARN logging, in serial pairs. Both matched
`-Safe` controls and six more one-switch pairs logged exit `0x887A0005` with
reason `0x887A0007` before the harness requested closure. Times from actual
title-process start, in seconds:

| Scan | One switch set to `0` | Runs A / B |
|---|---|---|
| 36 | None (`-Safe` control) | 63.05 / 55.06 |
| 37 | `VICTORY_RELAY` | Rendering at 180.26 / 180.33, no loss logged |
| 38 | `VICTORY_CARD_AWAKE` | 48.60 / 47.96 |
| 39 | `VICTORY_WIDE_BACK` | 57.04 / 69.91 |
| 40 | `VICTORY_INDIRECT_WINDOW` | 71.03 / 71.30 |
| 41 | `VICTORY_INDIRECT_BATCH` | 53.64 / 63.03 |
| 42 | `VICTORY_JOIN_COPIES` | 70.01 / 69.67 |
| 43 | `VICTORY_CARD_REHASH_RUNS` | 70.17 / 70.26 |

Relay off reached the cutscene in both trials, changed images through the
endpoint and rendered at about 5 fps (200.4 and 194.7 ms). Both processes
required the timed harness to stop them after requesting closure. Reports are
local under `D:\VIctory\reports\scan36\` through `scan43\`.

Relay off is the only pair with both three-minute endpoints and no logged
loss. It disables relay-exact and the implicit late wait and can bypass card
steps. The failing operation is still unknown. Use the tested `-Safe` plus
relay-off settings for the desktop RDNA 2 launcher default, then repeat the
measurement with a plain launch.

**RDNA 2 launcher default.** A plain `scripts\play.ps1` launch selects the
preset from the D3D12 adapter it actually opened. For AMD desktop Navi 21–24,
it uses the `-Safe` defaults with `VICTORY_RELAY=0`. Its defaults for
`VICTORY_THIN`, `VICTORY_JOIN_PARTS`, `VICTORY_UPLOAD_AHEAD`,
`VICTORY_UNDER_WIDE` and `VICTORY_LAND_ECHO` are `0`, `1`, `0`, `0` and `0`.
An explicit `-More` value overrides the preset. The explicit `-Safe` switch
keeps its previous defaults so it can reproduce the controls. The run log
shows the chosen ordinary-launch preset at INFO level.

**State after scan44.** Two plain Series S `play.ps1` launches with
`VICTORY_KEYS=8:Enter` and INFO logging selected the RX 6800 XT and the
`desktop-rdna2` preset without `-Safe` or an override to a GPU pass. No DXGI
removal appeared in either log. At 180.19 and 180.24 s, the runs were rendering
at about 5 fps (188.6 and 189.3 ms per frame). At 210.34 and 210.31 s, they
were still rendering (373.7 and 743.8 ms per frame), with changing foreground
images. Both needed a forced stop after the harness requested closure. The
opening cutscene was confirmed in both. Gameplay by the endpoint was
unverified. Local report: `D:\VIctory\reports\scan44\REPORT.md`.

The preset passed the two repeat checks. The exact failing GPU operation
remains unknown. Next compare title / all / spread affinity on the warm
cache and inspect the placement census alongside process memory.

**State after scans45–46.** Each affinity mode rendered for six minutes
on the RX 6800 XT with the ordinary RDNA 2 launcher profile and no logged
device loss. A repeat with `all` reached the timed close at 720.27 s without
a logged removal. It rendered a recurring view through about 630 s, then
the image changed substantially around 635 s. Player control was unverified
through the end of scan46.

The opening cutscene at title age 41–61 s was matched by window pictures
in `title` and `all`. Successful presents averaged 5.986 fps (167.07 ms,
p95 209.77 ms) and 5.960 fps (167.77 ms, p95 209.53 ms), respectively.
Four logged `title` CPU masks failed. All seven logged masks worked in
`all` and `spread`. The first `spread` run and the `all` repeat showed a
different rendering path, so matching the opening shots requires picture
evidence. In their visually matched 120–170 s segment, `spread` and `all`
averaged 5.971 fps (167.47 ms) and 5.689 fps (175.78 ms), respectively.
The gameplay phase of that segment was unverified. There is one observation
per mode on each path. Affinity stayed at its previous default in code.

`warm --used` found an empty opt-in pipeline book. The runs loaded the existing
D3D12 library. In the matched opening runs, snapshots recorded over 2,100
pipelines loaded versus 2–5 made around the measurement. Later scenes added
pipelines, and the fixed run order let later modes inherit the library.

Around 152 s, the census counted 18,968–19,182 MiB of title backing and a
separate 376–442 MiB of layer copies. Process working sets were 18,192–18,629
MiB then, with 24,177–25,245 MiB private bytes. The census adds per-resource
rows, where overlapping ranges can count twice, a recent copy can qualify
as filled once, and CPU reads are unobserved. Reclaiming title backing would
need unique eligible pages, completed GPU uploads, and byte-exact restoration
on CPU access. The existing staging-settle switch releases separate staging
allocations. No title-backing reclaim was measured.

Reports are local under `D:\VIctory\reports\scan45\` and `scan46\`.

**State after scan47.** A 780 s `all` repeat rendered to its timed
stop with no logged loss. The recurring over-the-shoulder view showed about
8 fps and 126.1 ms per frame near the stop. Mapped camera, pause and movement
taps gave no visible response. The input poll may have missed the taps.
Player control remained unverified and gameplay frame times remain unmeasured.
The report is local under `D:\VIctory\reports\scan47\`.

Next, use a repeatable playable checkpoint for the gameplay comparison. For
the GPU-loss mechanism, `VICTORY_RELAY=1` can distinguish relay-exact from
earlier relay behavior, and `VICTORY_RELAY=0` with `VICTORY_LATE_WAIT=3` can
test the late waits separately. The current preset is the measured workaround.

**State after scan48.** The plain RDNA 2 control with `all`
rendered through 210.36 s with no logged removal. It averaged 7.90 fps
(126.55 ms, p95 136.15 ms) in the visually matched recurring view.
`VICTORY_RELAY=1` logged the relay worker with `exact=false` and lost the
GPU at 45.63 and 45.24 s. `VICTORY_LATE_WAIT=3` with relay still off lost it
at 41.34 and 41.79 s. All four logged `0x887A0005` and `0x887A0007` with
empty DRED breadcrumbs. The stage-3 tests had 28 and 13 submissions ahead
at the reported loss. The latter had no recent pipeline creations in its
bounded device-removal history. None reached a matched FPS interval.
The report is local under `D:\VIctory\reports\scan48\`.

Stage 3 is sufficient to reproduce here. Relay-exact and the relay worker
are unnecessary for that reproduction. The exact failing operation remains
unknown. Leave the stable launcher preset in place while testing narrower
late-wait stages and other performance changes.

The ambient-light stand-in now uses a separate root signature for Radiance
and Air. Only Resolve binds an SRV for actual depth. This removes the old
UAV-as-SRV binding and preserves the look of the intended shader passes.
The focused test builds all six passes, and the game probe will check debug
messages and pass execution on the RX 6800 XT. The connection to any visible
glitch is unverified. Late depth-twin reads remain a separate defect to
reproduce on a synthetic draw before changing the live render state.

**State after scan49.** A plain RDNA 2 launch with the D3D12 debug
layer active recorded the ambient `Radiance` and `Resolve` passes at 39.78
and 40.33 s. Air remained disabled. There were zero severity 0/1 messages
and zero IDs 646, 1419 and 538. At 180.21 s it was rendering at about 8 fps
(132.9 ms) and had no logged GPU loss through the timed stop. The report is
local under `D:\VIctory\reports\scan49\`.

InfoQueue did report ID 1378 423 times, for a 1920x1080 viewport and scissor
on a draw with a smallest effective target of 1280x720. Results can be
undefined if that viewport is selected. ID 820 appeared eight times for
clear values differing from the optimized values, a performance warning.
Identify the offending draw and effective view sizes before changing the
viewport. The displayed artifact and the cause remain unverified.

**State after scan50.** The 1080p control averaged 7.918 fps
(126.30 ms, p95 132.21 ms) in the matched 120–170 s recurring view. With
`VICTORY_PORT_DESCRIPTORS=1`, all six descriptor hooks applied. That trial
averaged 8.083 fps (123.72 ms, p95 127.94 ms) in the same view, with ten
matched image anchors. Both rendered through the timed stop at 210 s with
no logged removal. Median descriptor scan time fell from 7.71 to 3.23 ms
per frame. The port also took 0.67 ms per frame for marked slots and 0.41 ms
for fallback checks, which reported a median 284 missed view records per
frame. A single small FPS gain and incomplete hook coverage leave the port
opt-in. Player control remained unverified.

The 720p output override changed the real swap chain to 1280x720, then the
title exited near 40 s with `0xC0000094` in its FidelityFX jitter path.
This was a title divide-by-zero, with neither DXGI removal code. Test the
built-in upscaler explicitly before considering a lower-output option.
The report is local under `D:\VIctory\reports\scan50\`.

A debug-only callback classifies ID 1378 while recording an ordinary draw,
composition draw, or depth-plane draw. A callback outside a tagged call
is counted as unknown. Confirm registration and compare callback totals
against the InfoQueue warnings before interpreting the attribution.

**State after scans51–52.** All 427 scan51 ID 1378 messages matched
callbacks from ordinary title `DrawInstanced` calls. The compositor,
depth-plane pass and unknown bucket each had zero. The title held past 180 s
without a removal in that debug run. The first several matching draws are
now logged with bounded view metadata so the exact bad binding can be studied.

`VICTORY_OUTPUT=1280x720` with `VICTORY_UPSCALER=6` applied both output
patches and the title's own upscaler, opened a 720p swap chain, and rendered
through 210 s without removal or the FidelityFX exception. It averaged
9.947 fps (100.53 ms, p95 107.75 ms) against 7.918 fps (126.30 ms, p95
132.21 ms) in the 1080p reference's recurring view. Ten local image anchors
matched after normalization. The FPS gain is about 26% for that view at lower
output resolution. Player control and an overall frame-rate gain remain
unverified. Keep 1080p as the default and use both overrides for the 720p trial.

With relay still off, the explicit late-wait stages 1 and 2 lost the GPU at
45.52 and 42.72 s with `0x887A0005` and `0x887A0007`. The failure can occur
with the stage-1 path, without stage-2 merging or stage-3 free present.
Leave late waits off by default. Reports for both scans are local.

Present now retains the actual base and overlay texture objects and leaves
source-state transitions to its list prelude under the submission lock. The
old path could publish a temporary copy-source state and restore a stale
state across another list's submission. The back-buffer barriers are still
recorded explicitly. A debug control and an explicit late-wait test are
needed to check this change on the RX 6800 XT. The race is a candidate for
incorrect barriers and is not established as the cause of the device loss.

**State after scans53–54.** The queue-order Present fix rendered
through 180 s with the D3D12 debug layer and actual two-plane composition.
There were zero severity 0/1 messages, zero 538, 646 and 1419, and no DXGI
removal. The patched late-wait stages 1 and 3 still lost the GPU at 45.90 and
42.10 s with the same DXGI codes. The presentation race fix therefore does
not resolve the late-wait loss. Keep the stable RDNA 2 defaults.

All 419 ID 1378 callbacks in the debug control were ordinary title draws.
The first 12 sampled draws had six vertices, a full 1920x1080 viewport and
scissor, a single 1920x1080 mip-0 color target (format 67), and a 1280x720
mip-0 depth texture with DSV format 20. Both were single-sampled. The actual
depth and stencil pipeline state is now logged alongside these views.
Determine whether the draw uses the smaller DSV before altering the binding.

The matched recurring scene in scan54 averaged 8.057 fps at 1080p and
10.052 fps at 720p with the title upscaler (124.12 and 99.49 ms per frame).
That is a second roughly 25% gain with ten matching local picture anchors.
Both rendered past 210 s with no logged loss. The launcher now chooses the
tested title upscaler when Series S output is explicitly set to 1280x720
and neither an upscaler override nor PC FSR is requested. The 1080p default
remains. Player control and 30 fps rendering remain unverified.
Reports are local under `D:\VIctory\reports\scan53\` and `scan54\`.

**State after scan55.** The plain 720p Series S request applied both output
patches and automatically selected the title upscaler. It rendered through
210.10 s with no device loss or FidelityFX exception. The matched 120–170 s
view averaged 10.056 fps (99.44 ms, p95 105.77 ms). This repeated scan54's
explicit-upscaler result, and was about 25% faster than its 1080p control.

The 1080p debug run confirmed the viewport mismatch involves a real depth
write. All twelve sampled ordinary draws used six vertices, a 1920x1080
viewport, scissor and color view, and a 1280x720 depth view. The pipeline
had depth enabled with all writes, an ALWAYS comparison, and stencil off.
Dropping the DSV would alter the draw's depth output. There were 432 ID 1378
messages and zero severity 0/1 messages. The game reached the timed stop
with no device loss.

Lowering the card-buffer threshold to 1 MiB gave 8.388 fps (119.21 ms,
p95 125.48 ms) in the same 1080p view, compared with scan54's 8.057 fps.
Median copy-back fell from 32.20 to 30.05 ms and card fetches increased
from 55.6 to 64.8 MB per frame. The card-copy footprint rose from 694 to
757 MiB. The first test held to the timed stop. The small gain still needed
the reverse-order repeat in scan56.

Stage-1 late waits with the card-awake helper disabled still reproduced
both DXGI codes at 74.97 s, 6.43 s after the first heavy sample. The startup
delay explains much of the longer process time. The helper is unnecessary
to reproduce the issue. Reports are local under `D:\VIctory\reports\scan55\`.

**State after scan56.** Stage-3 late waits with forced Present
queue draining disabled still logged both DXGI codes at 43.43 s. The
failure followed the first heavy sample by 2.24 s. Forced drains and the
card-awake helper are both unnecessary to reproduce the late-wait loss.

The reverse-order 1080p pair matched all ten 120–170 s anchors. The 1 MiB
trial averaged 8.250 fps (121.21 ms) and the fresh 4 MiB control 7.993 fps
(125.10 ms). Both held to 210 s with no logged loss. Median copy-back was
30.35 vs 32.45 ms. The copy footprint rose by 63 MiB, and card fetches rose
from 55.35 to 64.6 MB per frame. The first trial's pipeline additions carried
over to the control. With the repeat matching the direction and measured
memory usage, the ordinary desktop RDNA 2 launcher now uses 1 MiB when its
local memory budget is at least 14 GiB. Explicit overrides and the copy cap
take precedence as before. The report is local under `D:\VIctory\reports\scan56\`.

The depth-plane pass no longer overwrites descriptors in a global rotating
ring. Each used twin owns immutable shader-visible views until its lists
are retired. The focused depth and stencil reconstruction tests passed.
This fixes a view lifetime hazard. The observed early late-wait losses
were not shown to involve a wrap of the old ring.

The opt-in descriptor port now marks a still-tagged view when memcpy or
memmove touches the tag, index or generation bytes. The synthetic partial
and crossing-copy regression and four existing port tests passed. Tag
removals and unhooked writes still rely on the existing fallback. The extent
of the benefit in the game needs measurement before a default change.

**State after scan57.** A plain 1080p run selected the desktop
RDNA 2 profile, 1,024 KiB copy threshold and 2,048 MiB cap from a 15,569 MiB
local budget. It rendered to the 210 s stop with no logged removal. All ten
recurring anchors matched scan56, averaging 8.380 fps (119.33 ms,
p95 125.18 ms).

The 720p debug run reached 180 s and exercised the new immutable depth-view
path. It logged 27 positive depth-plane summaries and zero severity 0/1
messages, DXGI removals or FidelityFX exceptions. The 549 viewport warnings
were all ordinary title draws. The sampled 720p draw wrote to a 1280x720
color view and a mip-0 853x480 depth view under a 1280x720 viewport and
scissor. The smaller output preserves the same mismatch pattern.

The opt-in descriptor port also reached 210 s without loss, and its 8.352
fps (119.73 ms) was effectively tied with the plain 1080p run in ten matched
anchors. Base descriptor scanning fell from 7.38 to 3.10 ms per frame, with
0.68 ms for marks and 0.40 ms for fallback. All 198 port intervals still
reported zero copy-hook marks, with a matched median 273.78 fallback-missed
views per frame. The synthetic test covers the corrected partial-copy
behavior, which this game run did not exercise. Keep the port opt-in.
The report is local under `D:\VIctory\reports\scan57\`.

**State after scan58.** Setting VICTORY_UPSCALER=6 at 1080p Series S
gave 9.227 and 8.611 fps in two 210 s runs with zero logged removal.
Both matched ten anchors against the scan57 default's 8.380 fps in
the 120–170 s recurring view. The gain varied from 2.8% to 10.1% and
the repeat's p95 was slightly slower than the default. Keep 1080p
upscaler selection unchanged. A separate debug run reached 180 s with
zero severity 0/1 messages. It still reported 495 ID 1378 warnings and
showed a 1920x1080 color view with a 1280x720 depth view. The report
is local under `D:\VIctory\reports\scan58\`.

**State after scan59.** With stage-1 late waits and the
D3D12 debug layer, the first DXGI error occurred at 62.942 s. The log
had no severity 0/1 D3D12 messages before it. Seven ID 834 kernel-memory
errors were drained after the first removal and ID 234 reported that
the reporting context was idle when the hang occurred. Breadcrumbs
were empty. The warning timing leaves the cause open.

A one-list cap rendered to 210.742 s with no logged loss. It averaged
7.044 fps in ten matched anchors against the 8.380 fps synchronous
control. A two-list cap reproduced loss at 72.239 and 61.139 s. Caps
are tested after submitting and one submission can contain multiple
lists. These results support investigating overlap. Keep the normal
RDNA 2 profile. The source audit found shared mapped texture staging
can be rewritten while an earlier prelude still names it, including
within one submission. Its occurrence in the failing runs remains
unverified. The next check is to count those writes and use the result
to test a backing that stays immutable while the copy can read it.
The report is local under `D:\VIctory\reports\scan59\`.

**State after scan60.** The diagnostic switch
`VICTORY_STAGING_OVERLAP=1` counted detiles while recorded main-queue
texture uploads still named the same staging object. With the stage-1,
two-list cap, the first DXGI error was at 51.836 s. The fatal sample
counted 46,422 recorded uploads and zero tracked detiles. The last
periodic sample before that error counted 45,702 and zero. With the
ordinary launcher defaults, the run reached 180.402 s without loss
and counted 118,042 and zero. The observed reproduction leaves other
late-wait paths as the priority. The probe remains opt-in.

Rechecking scan57 found 33 frame summaries with dropped work. All 33
matched intentionally disabled ray-tracing builder dispatches within
rounding. That guard preempts host pipeline lookup. The viewport and
depth-target mismatch remains a separate rendering issue. The report
is local under `D:\VIctory\reports\scan60\`.

**State after scan61.** With stage-1 late waits and the
two-list cap, `VICTORY_CARD_STEPS=0` reproduced the loss at 78.233 and
51.387 s. Both logs confirmed the two-list cap and active late
submissions. Relay off already suppressed elected GPU card steps,
with zero card-step fills or copies reported in the earlier control.
This switch changes list upload allocation from mapped custom
buffers to standard upload buffers under the tested path. Both trials
still reported empty DRED breadcrumbs. Audit the one-sided buffer
shadows the GPU can be reading while later preparations refresh
them. The source documents `VICTORY_CARD_ALL=1` for separate GPU
backing and has a synthetic buffer-order test. The report is local
under `D:\VIctory\reports\scan61\`.

**State after scan62.** The existing synthetic buffer-order test
used stage-1 late waits and its required relay and copy-queue settings.
With shared backing, 12 of 18 reads took the last submission's bytes
instead of their own. With `VICTORY_CARD_ALL=1`, all 18 reads were
correct. This confirms the ordering defect and the effect of separate
backing in the fixture.

In the game, with relay still off and the stage-1 two-list cap, the
first trial with separate backing reached 180.188 s and averaged
9.396 fps against the 8.380 fps synchronous control across ten
matched anchors. The repeat lost the device at 68.614 s with empty
DRED breadcrumbs. The repeat's last periodic memory sample was
around 63.65 s. Up to that sample, private and resident memory,
commit headroom, and local GPU headroom were similar across both
trials. The setting keeps the synthetic check correct, while the
game's two-list path still loses the device. Keep the synchronous
profile. The report is local under `D:\VIctory\reports\scan62\`.

**State after scan63.** On the stable synchronous configuration,
`VICTORY_CARD_ALL=1` reached 180.279 s without loss and averaged
8.428 fps across ten matched anchors versus 8.380 fps for the
control. Median private memory in the same window rose from
24,955 to 25,355 decimal MB. There was no material frame-rate gain.
The report is local under `D:\VIctory\reports\scan63\`.

**State after scans64–65 (latest).** Both five-second memory trials
ran separately on the stable 1080p profile, reached 180 s and
matched ten anchors against scan57. `VICTORY_LIST_POOL_IDLE_S=5`
released zero lists in its log and averaged 8.352 fps.
`VICTORY_STAGING_SETTLE_S=5` averaged 8.367 fps. By the last census,
11 textures had settled and its cumulative staging-release counter
showed 5 MiB after truncation. These switches cover layer-owned
allocations. The larger title-memory reclaim remains unverified.
Both switches remain opt-in. Reports are local under
`D:\VIctory\reports\scan64\` and `D:\VIctory\reports\scan65\`.

Other open items:

- The COPY_DEST state bug (step 1 above). Card-side "title buffer … on the card" buffers are bound as root SRVs in the same ExecuteCommandLists batch that copied into them (debug layer id 538). See `shadow.rs` ~5372 and `host/card_steps.rs`.
- After the game plays: performance on the RX 6800 XT.
  - Compare `VICTORY_TITLE_AFFINITY` = title / all / spread.
  - The census says about 11 GB of title memory is used only by the card after its first fill. Giving that back and guarding it is the big RAM saving.

## Roles: Sol (orchestrator) and Terra (workers)

Work is split between one orchestrator, **Sol**, and worker agents, **Terra**.

**Sol** owns the investigation:
- Reads this file and keeps "What has been found" and "Next step" up to date. Commit those updates with the code.
- Decides the next step, then writes one self-contained brief per Terra agent: the goal, files or addresses, exact commands, what to write where, and what to report.
- Reviews every Terra result before acting on it. Keep confirmed facts separate from guesses.
- Makes or approves code changes, runs both clippy checks, and commits to `claude/practical-feynman-nwssrz`.
- Starts at most one game-running Terra at a time. Static and code Terras can run in parallel with it.

**Terra** agents do one bounded task each and then stop:
- **Game run:** build the diagnostics build, run `scripts\play.ps1` exactly as briefed (settings only through `-More`, `VICTORY_KEYS='8:Enter'`), collect logs, pictures and counters, and write `REPORT.md` under `D:\VIctory\reports\<scan>\`.
- **Static scan:** disassemble or scan the converted image with `dumpbin` or small scripts (read-only), and save the text output.
- **Code task:** one change in the repo, with both clippy checks passing. Hand the diff back to Sol; don't push unless Sol asks.

Every Terra follows these rules:
- Never copy, upload or commit game files, dumps or minidumps.
- Redact the Windows user and PC names as `<user>` / `<pc>`.
- Don't change Windows settings, the BIOS or the registry without the user's explicit OK.
- Report as follows:
  1. Did it finish?
  2. The facts asked for, as exact log lines and numbers.
  3. What it inferred, marked as a guess.
  4. Anything that differed from the brief.
