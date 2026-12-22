# Measuring UI performance

How the Qt Quick build's interface performance is measured on a Linux desktop,
and what was found with it. Numbers are from one machine (Omarchy, Hyprland
0.56-0.57, Qt 6.12, Mesa) and describe populations, not budgets.

## Setup

`tooling/perf/gitlama_perf.py` drives an optimized development build
(`cargo build -p gitlama --profile dev-opt`) through two development hooks:

- `GITLAMA_DEV_CONTROL=<file>`: the window runs the lines written to the file
  (`qml/GitLama/DevControl.qml`): every screenshot step (`tab:<n>`, `open:<path>`,
  `appearance:<json>`, ...), `shot:<png>` (saves the window without quitting),
  `mark:<label>` (a timestamped marker), `lagProbe:on` (logs how late a 10 ms
  timer fires, i.e. how long the GUI thread was blocked, and the size of every
  presented frame), `dump:<depth>` (the item tree), `observers:` (every item
  that observes the viewport, see below; also a `GITLAMA_SCREENSHOT` step) and
  `hide:`/`show:` an item by object name or index path, to bisect.
- `GITLAMA_DEV_SPANS=<ms>`: the pump logs its commands, tasks and projections
  (`driver.rs`, `trace.rs`) when they take at least that long. Qt property
  signals run QML bindings synchronously, so a projection's span includes the
  QML it triggers.

The tool also enables Qt's `qt.scenegraph.time.renderloop` timing and a
`QT_MESSAGE_PATTERN` with process time, so marks, spans, lag and frames share
one clock in the log.

Frames need a visible output: with the laptop panel off (DPMS) Hyprland sends
no frame callbacks. A headless output keeps the user's screen untouched:

```sh
hyprctl output create headless glperf
hyprctl eval 'hl.monitor({ output = "glperf", mode = "1920x1200@60", position = "5000x0", scale = 1.25 })'
python3 tooling/perf/gitlama_perf.py launch /tmp/perf ~/repositories/a ~/repositories/b   # moves to workspace 31
python3 tooling/perf/gitlama_perf.py steps /tmp/perf 2 to-a=tab:0 to-b=tab:1
python3 tooling/perf/gitlama_perf.py resize /tmp/perf
hyprctl output remove glperf
```

`GITLAMA_QML_DIR=<tree>` before `launch` runs another QML tree (for example
`git archive <rev> qml | tar -x -C <dir>`) for an A/B comparison, and
`GITLAMA_PERF_QT_RULES` adds logging rules (`qt.quick.viewport.debug=true`).
QML from a directory runs without the compiled bytecode the binary embeds, so
compare like with like.

`grim` captures stay black on a headless output; use `shot:` instead. Frame
gaps include idle time, so GUI blocking comes from the lag probe and GUI-thread
CPU time, not from `perWindowFrameDelta`.

For native stacks, `perf record -e cpu-clock:u --call-graph dwarf --user-callchains`
works without privileges when it starts the process (hardware `cycles` are
unavailable at `perf_event_paranoid=2`, and `ptrace_scope=1` forbids attaching) (`-D -1 --control
fifo:...` records only the interesting window). `qmlprofiler` needs QML
debugging compiled in and was not used.

## Findings (2026-12-22): hidden `ImageDiffView` canvases, minimap `Canvas`, and per-pixel row relayout

Measured on Hyprland 0.57.2, Qt 6.12.1, Mesa, a headless `3840x2160@120` output at
scale `1.5`, the GitLama repository with History and a commit diff open (and Changes
mounted when the worktree had edits).

- **Hidden image-diff checkerboards.** `ImageDiffView` was eagerly instantiated in
  both `WorkingDiffPane` and `InspectorView` even for text diffs, keeping four
  `306×470` / `612×470` checkerboard `Canvas`es alive whose `onWidthChanged` /
  `onHeightChanged` handlers called `requestPaint()` on every resize step even while
  `visible: false`. Each step re-flushed `QQuickContext2D` through
  `QRasterPaintEngine::fillRect` (~9,000 `fillRect` calls across the four canvases,
  up to 40% of GUI-thread CPU) and scheduled an extra frame on width-only resizes.
  `ImageDiffView` is now lazy-loaded via `Loader` only when an image diff is active,
  and its internal checkerboard `Canvas` is itself lazy-loaded and guarded by
  `visible`.
- **Spellcheck `Canvas`.** Vendored Meridian `07d9a48` (`meridian_ui #17`)
  lazy-loads `MeridianSpellCheck`'s underline `Canvas` behind a `Loader` active
  only when spellchecking is active and at least one misspelling is present, so
  disabled or clean text fields (such as search inputs) no longer allocate or
  repaint an empty `Canvas` during resizes.
- **Minimap `Canvas` and tag `Canvas`.** `DiffView`'s `minimapCanvas` previously
  bound `anchors.fill: parent` without decoupling geometry, so `QQuickCanvasItem`
  re-flushed on every height step. It now keeps its painted dimensions during resize,
  stretches on the GPU via `transform: Scale`, merges adjacent same-color buckets,
  and repaints crisply `120 ms` (`GitLamaLayout.resizeSettleDebounce`) after resize
  pauses. `RefChip` lazy-loads its tag `Canvas` so branch chips do not instantiate
  one.
- **Row scissor nodes and per-pixel width relayout.** `HistoryRow` and `DiffView`
  replaced unconditional `clip: true` with conditional clipping (removing ~100
  `QSGClipNode` batch breaks) and hold inner row `layoutWidth` for `120 ms` during
  active resize so elided labels do not re-shape on every configure pixel.
- **Result.** Alternating A/B runs (`GITLAMA_QML_DIR`, `1600×1000 ↔ 1200×720`, two
  cycles each, above `compactBreakpoint`):

  | Resize | Before: WL med / p90 | After: WL med / p90 | Before: GUI CPU/size | After: GUI CPU/size |
  | --- | --- | --- | --- | --- |
  | Diagonal | 16.5–17.0 / 21.6–21.8 ms | 4.6 / 5.3–5.5 ms | 17.0–17.3 ms | 6.1–6.5 ms |
  | Width-only | 18.1–18.7 / 21.5–21.7 ms | 2.6–3.6 / 3.6–4.0 ms | 18.4–18.7 ms | 4.2–5.2 ms |

  Width-only resizes dropped from `2.0×` presented frames per size (`111–112` for
  `55–56` sizes) to `1.01×` (`78` for `77` sizes). In the compiled `dev-opt` build
  (`1500×940 ↔ 900×600`, 3 cycles on 4K@1.5), GUI CPU fell from `1420 ms` (87%,
  `13.0 ms/size`) to `810 ms` (44%, `6.8 ms/size`), `polish` fell from `145–628 ms`
  to `0 ms`, `sync` from `53 ms` to `0 ms`, `render` from `182 ms` to `20 ms`, and
  `QRasterPaintEngine` disappeared from `perf`.

## Findings (2026-12-15): empty labels observing the viewport

Measured on Hyprland 0.57.2, Qt 6.12.1, Mesa, a headless 1920x1200@1.25 output,
the GitLama repository with History and a commit diff open (8,665 items).

- **Cause.** Qt's `Text` sets `QQuickItem::ItemObservesViewport` when it is
  created and clears it only when its text is first set to a *different*
  value (`qquicktext.cpp`, unchanged on Qt's dev branch). A label that starts
  empty never is: hidden counts, `MeridianSwapText`'s leaving text, rolling
  number digits, blank diff line numbers. 414 items observed the viewport
  (345 in Changes, 12 on the welcome screen). Each one keeps subtree
  notification on for all its ancestors, so every geometry change walked the
  whole window (`QQuickItemPrivate::transformChanged`, 29% self time of the
  GUI thread during a resize), and each one repainted itself on every walk.
- **Not the cause.** `TextEdit` (diff lines, `MeridianSelectableText`) observes
  only text over 10,000 characters; `qt.quick.viewport.debug` prints "sees
  that ... moved" for every `TextEdit` the walk reaches, observing or not.
  The `observers:` step reads the flag itself.
- **Fix.** `MeridianText` starts from a zero-width space (Meridian `80ebd71`):
  Qt applies the type's literal before an instance's value, so the first
  value, empty included, is a change. A `Component.onCompleted` reset for
  labels that set no text doubled `Text` creation cost and was left out;
  such a label keeps the invisible placeholder (`observers:` counts them).
- **Result.** No item observes the viewport on any screen checked; offscreen
  screenshots of welcome, History (light, dark) and Changes are
  pixel-identical. `transformChanged` fell to 1.2% self time. In one process,
  clearing the flags cut GUI-thread CPU for the same 126 resize requests from
  3.4-3.7 s to 2.0-2.2 s (three runs each). Alternating processes (QML from
  the tree, 168 requests, four runs each): median GUI CPU per presented size
  51 ms before and 36 ms after, 49-55 against 69-90 presented sizes.
- **Probe, idle machine.** `~/dev/temp/wayland-resize-probe`, same build
  with and without the Meridian change (QML from the tree), History with a
  commit diff selected, three alternating runs each:

  | Output | Before: sizes/s | Before: median | After: sizes/s | After: median |
  | --- | --- | --- | --- | --- |
  | 1920x1200@1.25 | 53-55 | 13-18 ms | 67-68 | 7.1-8.7 ms |
  | 3840x2160@2 | 41-53 | 16-20 ms | 51-75 | 8.3-11 ms |

  GUI CPU at 1920x1200 went from 108-116% to 99-106% of a core. The 51 sizes/s
  4K run got only 65 requests/s from the compositor; the others got about 90.
  The target of at least 60 sizes/s holds at 1920x1200 and in two of three 4K
  runs. The median of 6 ms or less (configure to commit) is not reached; p90 is
  17-19 ms.
- **Remaining cost** (GUI thread, inclusive, 1920x1200 drag after the change)
  has no single owner: expose and render 17% (most of it the RHI frame end),
  geometry propagation 15%, polish 12%, binding updates 9%, scene graph sync
  8%, `Loader` geometry 7%, delegates created as the window grows 5%, text
  layout and shaping of elided labels 7%. Delegates added during the drag still
  switch subtree notification back on once each, before their bindings settle;
  together all walks now cost about 2%. Going further means doing less work
  per size (fewer width-bound bindings and anchors in the rows), not removing
  one hotspot.

## Findings (2026-11-28)

Repositories: GitLama itself (950 commits), a 2,700-commit repository and
fdroiddata (123,000 commits, 75,000 files, 70,000 directories).

| | Before | After |
| --- | --- | --- |
| Idle, fdroiddata open (any tab) | 1.9 cores (GitLama 105%, Git 84%), 28 repaints/s | 0.1 core, no repaints |
| Interactive resize, sizes shown per second (75 requested) | 29 | 55-68 |
| Tab switch, settle (small/medium repository) | 0.9-1.4 s | 0.4-0.6 s |
| Tab switch, longest GUI stall | 100-380 ms | 40-60 ms |
| First repository open from the welcome screen, longest GUI stall | 920 ms | 70-80 ms |

- **Polling watcher on large trees.** A worktree with more than 50,000
  directories exceeds devmil-git's native watch limit and falls back to
  polling. The repository worker asked the poller for events every 25 ms and
  each call rescanned up to 50,000 paths; the truncated scan reported an
  overflow every time, so every scan also ran a full `git status`. devmil-git
  now scans at most once per poll interval (longer when a scan is expensive)
  and asks a truncated tree for a full refresh when it first stops short and
  then every 30 s.
- **Resize at half rate.** Qt 6's ListView requests one more frame after every
  height change (also in a minimal scene, not GitLama-specific); with the
  basic render loop's blocking swap each resize step waited a vsync for it.
  The main window presents with swap interval 0 on Wayland; animation frames
  stay paced by frame callbacks. The threaded render loop was worse (21
  sizes/s). Interactive resize now renders about 110 fps at 80-90% of a core
  while the pointer moves.
- **Workspace construction.** The first open built the whole workspace in
  the signal that announced the first tab; it now loads asynchronously while
  the welcome screen stays.
- **Whole-list rebuilds.** The inspector's file lists were arrays inside the
  inspector state, so every state change rebuilt them; they are keyed row
  models now. The closed repository details panel re-evaluated its content on
  every workspace change (about 10 ms each).
- **Remaining tab-switch cost** is spread over three pump passes (workspace
  and History projection, inspector state, diff document) of 10-35 ms each,
  plus one 20-50 ms polish frame that creates the new diff and History rows.
  Each state object is one JSON value, so any change re-evaluates every
  binding that reads it; splitting the larger states (inspector, workspace
  `active`) into narrower properties is the next step if switching should get
  faster.

Not measured: macOS, Windows, X11, physical pointer drags (the compositor's
configure rate may differ from scripted requests), multi-monitor moves.
