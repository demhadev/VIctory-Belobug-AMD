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
- Game dump at `D:\High seas\Game\game_scarlett_master.exe` (build 1.0.2.1,
  BLAKE3 b99f876b74d4a77f…). Repo checkout at `D:\VIctory\VIctory-Belobug-AMD`.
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
  `scripts\play.ps1 -Exe 'D:\High seas\Game\game_scarlett_master.exe' -Console series-s -More @{ VICTORY_KEYS='8:Enter'; VICTORY_PATCH='5267747:0F84AE050000:0F8432050000'; VICTORY_D3D12_DRED='light' }`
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

## Next step (pending: scan27)

Main suspect: a translated shader loop running far too long on RDNA 2. Loops are capped at 2^20 iterations by default (`crates/victory-shader/src/emit/mod.rs`, `loop_limit`).

The test to give the user:

```text
Up to two game runs, as scan24 run A (same play.ps1 line and -More, heavy apps closed, TdrDelay not set). Write only under D:\VIctory\reports\scan27\run-a and run-b; redact user/PC names; never copy game files. Pictures every 5 s from 30 s.
Changing the loop limit changes every translated shader, so the first run recompiles everything. Allow 6 minutes.
Run A: add VICTORY_SHADER_LOOP_LIMIT='4096'.
Run B: only if A gets past the title card without a GPU reset: VICTORY_SHADER_LOOP_LIMIT='65536'.
For each run report: GPU lost or not (and when); how far the pictures got and what they show; whether the cutscene played and sounded right; fps, ms/frame and draws/frame every 10 s after the title card; the "when the host device went" line if any.
```

What to do with the result:

- **A survives, B doesn't:** a runaway loop. Bisect the pipelines first made near the title card with `VICTORY_SKIP_PIPELINES=<hash,...>` (diagnostics). Then fix that shader's translation in `crates/victory-shader`.
- **A still resets:** bisect with `VICTORY_SKIP_PIPELINES` over the pipelines from the "pipeline library: made" log lines in the last seconds before the loss.

Other open items:

- Pending suggested task: a COPY_DEST state bug. Card-side "title buffer … on the card" buffers are bound as root SRVs in the same ExecuteCommandLists batch that copied into them (debug layer id 538). See `shadow.rs` ~5372 and `host/card_steps.rs`.
- After the game plays: performance on the RX 6800 XT.
  - Compare `VICTORY_TITLE_AFFINITY` = title / all / spread.
  - The census says about 11 GB of title memory is used only by the card after its first fill. Giving that back and guarding it is the big RAM saving.
  - Also try `VICTORY_STAGING_SETTLE_S` and `VICTORY_LIST_POOL_IDLE_S`.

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
