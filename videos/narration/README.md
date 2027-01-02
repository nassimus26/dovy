# Narration lines

Added lines in the narrator's voice (Kokoro `af_heart`, speed 1.0, 24 kHz), made with
`kokoro-onnx` 0.4+ on onnxruntime 1.32 (Python 3.12) and the model files
`kokoro-v1.0.onnx` / `voices-v1.0.bin` from the kokoro-onnx GitHub release `model-files-v1.0`.

- `make.py` generates the WAVs.
- `splice.py IN OUT t:wav:bedStart:holdAt ...` inserts each line at time `t`: the picture holds
  the frame at `holdAt`, and the line plays (+10 dB, limited) over a looped 1.2 s stretch of the
  video's own music starting at `bedStart`.
- `subs.py` shifts the subtitle cues after each insertion and adds the spoken line.

Used on 19 Dec 2026:
desktop `51.6:tests-private.wav:74.72:51.35 60.35:no-async.wav:74.72:60.30 169.55:ui-tests.wav:180.31:169.25`,
mobile `66.85:ui-tests.wav:33.02:66.60`.

## Services scenes (19 Dec 2026)

Two scenes after "SQL checks at compile time" in the desktop video (at 2:51.2, 19.3 s and 18.7 s),
one after "Web services" in the mobile video (at 1:21.4, 12.3 s): Spring Boot's building blocks
(dependency injection, repositories, relations, transactions, configuration, mappers) and the code
of a repository and a transactional service, with what each part gives.

- `scenes/make_services.py`: the voice lines (`services-*.wav`).
- `scenes/plate.py`: a clean background plate from the video's own frames (most common value per
  pixel over 41 frames, content areas filled smoothly, the 54 px dot grid redrawn).
- `scenes/services.swift`: draws the frames (Red Hat Display and Red Hat Mono, the videos' fonts,
  OFL, from Google Fonts). `services a|b|ma plate.png outDir frames 30 voice1At voice2At`.
- `scenes/clip.py`: frames + the video's own music (music-only stretches chained with cross-fades)
  + the voice at +10 dB, limited; then the clip is cut into the video at a scene boundary.

## Alpine line (mobile, 19 Dec 2026)

The deploy scene now says "or even in an empty container" (`alpine-m.wav`, `scenes/make_alpine.py`); its caption was redrawn with `scenes/cap.swift` over a patch that erases the old one, and the scene holds its last still frame 2.26 s longer. The desktop video already said it.

## Monitoring scene (20 Dec 2026)

One scene after "No VM. Instant start." in both videos: desktop at 5:53.533 (24.5 s), mobile at
2:42.600 (9.27 s). `dovy monitor` live in a terminal card (stats, live charts, then the profiler's
flame graph), then `/metrics` in the Prometheus format, `@Timed`, and performance tests.
Described in the present tense; Grafana is not named in the videos.

- `scenes/make_monitor.py`: the voice lines (`monitor-a.wav`, `monitor-b.wav`, `monitor-m.wav`).
- `scenes/monitor.swift`: draws the frames over `plate_clean.png` (desktop) and `plate_mob.png` (mobile).
  `monitor a plate.png outDir 735 30 0.8 14.3`, `monitor ma plate.png outDir 278 30 0.7 6.2`.
- `scenes/clip.py` with the music-only stretches 85.886, 96.586, 120.606, 130.976 and 307.533 (desktop)
  and 33.28 and 138.634 (mobile), 1.2 s each; then the clip is cut in at the scene boundary with one
  re-encode (libx264 crf 20, stillimage), and `addcues.py` shifts the subtitles.

## Validation, security and plain-program size (21 Dec 2026)

Two scenes after the Spring Boot scenes (desktop at 3:29.233, 25.8 s and 26.3 s; mobile at 1:33.767, 9.6 s and 7.9 s;
Arabic desktop at 4:11.767, 32.2 s and 34.3 s; Arabic mobile at 1:51.333, 11.2 s and 11.3 s), cut in with `cutin.py`:
validation (`scenes/validation.swift`, `scenes/make_validation.py`) and security (`scenes/security.swift`,
`scenes/make_security.py`), both core features. Database versioning is a package, so it has no scene.
The desktop videos also say a plain program is a file of about one megabyte, after the Java comparison
(English 5:34.9 and Arabic 6:31.2 before the scenes, `splice.py`, voice `size-a.wav` and Arabic line 96).
Arabic lines: `../arabic/scenes-2026-12-21.ar.json`, voiced by Hamed. Measured on 21 Dec: a minimal web service
uses about 5.5 MB of memory on Linux, as the video says.

## Memory scene redrawn (21 Dec 2026)

The AI benchmark scene ("Up to 28× less memory", from a 17 December run that never reproduced) is replaced by
`scenes/memory.swift`: 12× less memory than PyTorch on average, up to 18×, from five runs of each model
(`bench/PERF.md`, "peak memory of the AI suite, five runs each"). Voice `scenes/make_memory.py`, Arabic lines 97 and 98.
Replaced spans, cut in with `cutin.py IN OUT A-B CLIP` and subtitles moved with `replacecue.py`: desktop 131.767-142.600
(now 12.6 s), mobile 52.833-58.000, Arabic desktop 163.833-175.733 (now 15.1 s), Arabic mobile 64.567-71.067 (now 6.7 s).

## Music beds fixed (21 Dec 2026)

The clips cut in on 21 Dec (validation and security in the Arabic videos, the memory scene in all four) had narration
in their music bed: `clip.py` loops 1.2 s stretches of the video's music, and some stretches were stale. In the English
videos 307.533 (desktop) and 138.634 (mobile) had been music-only before the validation and security scenes moved the
narration onto them; in the Arabic videos none of 5.34, 190.47, 229.08, 360.42, 438.75 (desktop) or 163.05, 195.09
(mobile) was music-only. Heard as "a self-balancing torch" under the memory line. The eight clips were rebuilt over
the English desktop's stretches 85.886, 96.586, 120.606 and 130.976, which come before every insertion, and cut in at
the same spans with the same lengths, so the subtitles did not move.

Before any clip is built: measure every bed stretch in the exact source file with demucs (vocals / total RMS about
0.00 to 0.01), because a stretch's time is valid only for the version it was measured in. After it is cut in:
transcribe the inserted span of the final video with faster-whisper and check that only the intended lines are heard.

## 23 December 2026: the repeat, the panel and the "best ideas" line

- `tidy.py` cut the desktop scene that said the 0:12 one again (English 1:26, Arabic 1:51) and brought the panel of
  "Private by default" in once, when the voice reaches it. Arguments, frames of the videos before this change: English
  `1415 1600 1420 1552 1725 2600 2724`, Arabic `1685 1900 1690 1876 2113 3331 3455`.
- "Modern ideas. One language." now says that Dovy also leaves out the drawbacks and adds new ideas of its own, in all
  four videos: `scenes/make_ideas.py` and `../arabic/scenes-2026-12-23.ar.json` for the voices, `scenes/ideas.py` (with
  `scenes/text.swift`) for the pictures, `scenes/clip.py`, `cutin.py` and `replacecue.py` as before. Scene lengths:
  7.9 s and 7.8 s (English desktop, mobile), 8.7 s and 8.6 s (Arabic).
- The music-only stretches of the English desktop moved: 85.886 is gone (the cut crosses it); the others are now at
  96.319, 120.339, 130.709 and 307.266.

## "Simple: faster training, and less memory" (26 December 2026, later)

The owner missed the answer after the question, and asked that the CPU chart come in the middle of it. Both voices
now say "Simple: faster training, and less memory. On the CPU, for instance, ..." (the mobile one had no "Simple"
sentence). In `scenes/gpu.swift`, `tChart` is when the PyTorch/Dovy comparison leaves and the CPU chart comes, in
the middle of that sentence, under the big title "Faster training. / Less memory."; `tCPU` is now only when the
title becomes "12x less memory.". The small ticks on the desktop heading are gone, and the mobile pause after the
question is 0.35 s again. Desktop scene 28.4 s (852 frames), mobile 22.3 s (669 frames). This supersedes the
lengths in the section below.

## PyTorch next to Dovy-AI in the question (26 December 2026)

The owner asked that the question "why rewrite a model?" show the same small model in PyTorch and its Dovy-AI
equivalent, with an arrow between them: side by side on desktop, one above the other on mobile, animated in the
order PyTorch, arrow, Dovy, and the Dovy code staying a second before the charts. `compare()` in `scenes/gpu.swift`
draws it; the big title now starts with the first answer and the heading "Why rewrite in Dovy-AI?" sits above the
two windows.

- Both programs were run with `x` and `y` defined above the lines shown: PyTorch (system Python) and Dovy 0.5.1.
  Both train the same two-layer classifier with Adam and cross-entropy. Change one only with the other.
- Desktop: same voice and length (28.0 s, 840 frames). Mobile: the pause after the question is 1.25 s instead of
  0.35 s so the Dovy code stays a second (`make_gpu.py`); the scene is 20.0 s (600 frames), mobile video 4 min 40 s.

## GENTA named for what it is (26 December 2026)

The owner asked that the voice say shortly what GENTA is, in his words: "GENTA, a research general-purpose AI
model". Both lines of `scenes/make_gpu.py` say it (the desktop one said "a model that learns text, speech, audio and
video" before, the mobile one nothing). The desktop scene keeps its length (28.0 s, 840 frames); the mobile one is
19.0 s (570 frames). Both videos were rebuilt from the crf 20 base with the three cuts in the order AI, math,
annotations. Desktop 10 min 38 s, mobile 4 min 39 s. The lengths and times given for the AI scene in the sections
below are those of the day before.

## Debugging into generated code, and the SQL error in the editor (26 December 2026)

Two requests of the owner. On the annotations scene: "a user expect the ide to enter the implementation code and see
the variable affectation, this is what interest people, not the dovy expand". On the SQL scene: "animate a query
exemple whith an error in the sql to show ide pointing the error before even compiling", and "do not remove what is
already there just improve the seen".

- **Annotations scene, redrawn** (`scenes/annot.swift`, `scenes/make_annot.py`; desktop 28.733 s, 862 frames, in
  place of the 26.0 s one at 1:53.967; mobile 14.533 s, 436 frames, in place of the 13.0 s one at 0:34.100). The
  first half is as before (no getters, `@Data`, `@Builder`). The second half is the debugger: a breakpoint on the line
  of `@Builder`, `customer.generated.dovy` opening, the current line going 12, 13, 16, 17, 20 in `build()` with
  `__v_id` and `__v_name`, then (desktop) stepping out to line 6 of `customer.dovy`. `dovy expand` is gone from it.
- **SQL scene, second half added** (`scenes/sql.swift`, `scenes/make_sql.py`; desktop 9.3 s, 279 frames, cut in at the
  end of the original scene, 4:37.4 of the file of 25 December; mobile 5.467 s, 164 frames, at 0:56.867). The original
  footage is untouched and plays first. The new half keeps its title and adds an editor: the query is typed with
  `custmer`, the word is underlined, and the problem is listed with the compiler's own words.
- Both need **Dovy 0.5.2**: it is the first compiler that writes the generated file and gives generated code its
  lines, and the first whose language server is given the schema of the migrations (before, only a build reported a
  wrong column, and on the method's name). What was run, on that compiler:
  - `lldb` on the program on screen: the stops, the line numbers and the values are its output
    (`(Int?) __v_id = (some = true, value = 1)`, shown as `__v_id = 1`). `debugger.rs` holds the same through
    `lldb-dap`, which is what the editors use.
  - `==` and `hash` of `@Data` have no Dovy code and are stepped over: the scene steps the builder only.
  - The editors closing the generated file when the debugger leaves it is written in both plugins and compiles; it
    was not watched in a running IDE, so the scene shows the debugger back in `customer.dovy` and nothing about tabs.
  - The SQL project (`migrations/0001_create.sql` with `orders (id, customer, total)` and the query on screen):
    `dovy check` and `dovy lsp` report "the table `orders` has no column `custmer`; did you mean `customer`?" on the
    word `custmer`.
- `cutmulti.py IN OUT A-B=clip A=clip` cuts several clips in one re-encode:
  `113.966667-139.966667=annotations 277.4=sql` (desktop) and `34.1-47.1=annotations 56.866667=sql` (mobile), on the
  crf 20 files of 25 December. Music from the crf 20 desktop file of 23 December (`outD.mp4` here) over the usual four stretches. A first cut took `full.wav`, whose stretches hold narration: the owner heard two voices. Transcribe each clip alone before cutting it in.

## The desktop video plays 5.5% faster (26 December 2026)

The owner asked for the desktop video, 10 min 50 s with the two scenes above, to come under 10 min 20 s "without
losing something important". Nothing is cut: the last encode plays the whole file 1.055 times faster with the pitch
kept (`setpts=PTS/1.055,fps=30` and `atempo=1.055`, crf 27, 128k audio), which gives 10 min 16 s. The pauses could
not pay for it: speech alone is 9 min 35 s and the pauses sit inside animated scenes.

- Scenes are still cut into the crf 20 file at normal speed (`outD10.mp4` that day), and the speed is applied last.
- `videos/narration/Dovy-Presentation.1x.srt` holds the subtitles at normal speed: `addcues.py` and `replacecue.py`
  work on it, then `speed.py Dovy-Presentation.1x.srt ../Dovy-Presentation.srt 1.055` writes the published ones.
- The mobile video is at normal speed.

## Annotations scene (25 December 2026, night)

The owner asked for a scene on the Lombok equivalents (`@Data`, getters, setters) and on how the code an annotation
generates is debugged. It is in the two English videos, after the encapsulation scene on desktop (1:53.967, 26.0 s,
780 frames) and after "Modern ideas. One language." on mobile (0:34.100, 13.0 s, 390 frames).

- `scenes/make_annot.py` (`annot-a.wav`, `annot-m.wav`), `scenes/annot.swift` (`annot a plate_clean.png outDir 780 30
  0.5 fontsDir`, `annot m plate_mob.png outDir 390 30 0.5 fontsDir`), `cutin.py IN OUT 113.966667 clip` and
  `cutin.py IN OUT 34.1 clip`, `addcues.py` with shifts 26.0 and 13.0.
- What was checked on Dovy 0.5.1, and what the scene may say:
  - `@Data` and `@Builder` on a class work (`==`, printing, `copy`, `builder()`). There is no `@Getter` or `@Setter`:
    a `pub var` field is read and written directly.
  - `dovy expand` prints the members a hand-written annotation generates with `quote`. It prints nothing for the
    built-in `@Data` and `@Builder`, so the voice says "your own annotation".
  - In `lldb` a breakpoint on a generated method hits and the method is in the call stack by name. Every line of it
    maps to the line where the annotation is used, so **stepping line by line inside generated code does not work**.
    The scene says "the debugger stops in it, by name" and nothing more. If the compiler gains real line positions,
    the scene can be strengthened.
- The code, the `dovy expand` output and the two `lldb` lines on screen are real output of 0.5.1.
- Desktop 10 min 38 s (32.0 MB, crf 27), mobile 4 min 36 s (29.4 MB).

## The two question scenes (25 December 2026, evening)

The owner asked that the AI scene's question sound like a question and not open on an almost empty screen, and that
the math scene be rebuilt the same way: a question, then the reasons. Both are in the two English videos.

- **Voice.** A long "why" question came out flat. Each question is now voiced on its own, as two short questions
  whose second is a fragment ("But why would someone rewrite a whole model? From PyTorch, to Dovy AI?", "So why
  should a mathematician use Dovy? Or a data scientist?"), then 0.35 s of silence, then the answer. Of twenty
  wordings measured, this shape ended highest (about 2 semitones above the voice's median, against 0 before). That
  is a pitch measurement on the wav files; nobody listened.
- **AI scene** (`scenes/make_gpu.py`, `scenes/gpu.swift`, `ai-a.wav`, `ai-m.wav`): while the question is asked the
  card shows a PyTorch training script (`train.py`), then the CPU chart, then GENTA. Desktop 3:14.400 to 3:42.400
  (28.0 s, 840 frames), mobile 1:19.267 to 1:35.467 (16.2 s, 486 frames).
- **Math scene** (`scenes/make_math.py`, `scenes/math.swift`, `math-a.wav`, `math-m.wav`): "Why Dovy for math and
  data?", four reasons ticked as they are said (reads like the math, native speed, checked before it runs, your tools
  stay) and the tools as chips. It replaces "Write math as it reads" and "Data science, typed" on desktop (2:23.133
  to 2:45.333, 22.2 s, 666 frames) and "Math and data science" on mobile (0:53.867 to 1:05.267, 11.4 s, 342 frames).
  The code on screen runs on Dovy 0.5.1 and prints the two values in its comments; the code of the old scene
  (`Matrix.of`, `a.solve`, `stats.mean`) does not compile. No speed figure against Python is given: none is measured.
- Built from the crf 20 files that hold the safety scene and the old scenes: `cutin.py` at 184.1-196.7 then at
  143.133333-155.033333 (desktop), at 72.3-77.5 then at 53.866667-58.3 (mobile), the later cut first.
- Desktop 10 min 12 s (30.5 MB, crf 27), mobile 4 min 23 s (27.7 MB). Speech around all four cuts transcribed and
  read; frames at all eight joins looked at.

## AI benchmark scene: why rewrite a model in Dovy-AI (25 December 2026)

One scene holds both comparisons with PyTorch in the two English videos. The owner first asked for GENTA's GPU
benchmark as the reason to move a model to Dovy-AI, then found it redundant beside the older memory scene ("12x
less memory"), so the two were merged and the memory scene is gone from the English videos. It sits where the memory
scene was: desktop 3:04.100 to 3:31.100 (27.0 s), mobile 1:12.300 to 1:28.000 (15.7 s). Desktop video 10 min 0 s,
mobile 4 min 16 s.

- `scenes/make_gpu.py`: the voice lines (`ai-a.wav`, `ai-m.wav`). The question, the two reasons, then "On the CPU"
  (the small models: 12 times less memory on average, up to 18, no warm-up) and "on the GPU" (GENTA: 2 to 4.5 times
  faster on four tasks out of five, up to 30% less memory). The two memory figures are never blended: each is said
  and drawn with what was measured.
- `scenes/gpu.swift`: draws the frames. `gpu a plate_clean.png outDir 810 30 0.5 fontsDir`, `gpu m plate_mob.png
  outDir 471 30 0.5 fontsDir`. The title is the question, then each answer; the card shows the CPU chart of
  `memory.swift`, then GENTA's five tasks (time, then peak memory, figures of `site/suites/dovy-ai.json`). The
  vocabulary task, 1.2 times slower, stays on screen in amber. Wherever GENTA is named, `dovy.cc/genta.html` is on
  screen (the owner's rule).
- Built on the crf 20 files that hold the safety scene and the old memory scene: `scenes/clip.py` over the music-only
  stretches 4.9-6.85, 148.97-150.08, 172.97-174.13, 318.4-319.6, then `cutin.py IN OUT 184.1-196.7 clip` (desktop)
  and `cutin.py IN OUT 72.3-77.5 clip` (mobile; the range ends after one stray frame of the next scene's
  predecessor), and `replacecue.py` plus `addcues.py FILE 99999 0 ...` for the subtitles.
- The desktop file is encoded once more at crf 27 with 128k audio (29.5 MB) to keep the site under its host's space
  limit; the mobile file is the crf 20 cut (26.3 MB).
- Checked: the spans around both cuts, transcribed with faster-whisper, hold the previous scene's last line, the new
  lines and the next scene's first line, nothing else; frames at both joins looked at.
- The voice says "Genta" with a soft g. `memory.swift` and `make_memory.py` stay for the Arabic videos, which still
  have the old memory scene and neither the safety scene nor this one.

## Safety scene (24 December 2026)

The safety scene is in the two English videos since 24 December: desktop at 0:36.767 (frame 1103, 26.6 s and 26.0 s,
after "C edges ahead of Dovy by about one percent"), mobile at 0:10.800 (frame 324, 15.5 s, after "ahead of C, Rust,
and Python"). The desktop video is now 9 min 46 s and the mobile one 4 min 5 s.

- `scenes/make_memsafe.py`: the voice lines (`safe-a.wav`, `safe-b.wav`, `safe-m.wav`).
- `scenes/memsafe.swift`: draws the frames. `memsafe a plate_clean.png outDir 798 30 0.6 fontsDir`,
  `memsafe b plate_clean.png outDir 780 30 0.5 fontsDir`, `memsafe m plate_mob.png outDir 465 30 0.5 fontsDir`.
  The moments inside each scene are the words' times in the voice files (faster-whisper, word timestamps).
- `scenes/clip.py` over the English desktop's music-only stretches, measured that day with demucs on the whole
  soundtrack: 4.9-6.85, 96.37-97.48, 120.37-121.53 and 265.8-267.0 (all before the cut or measured in the source file;
  they move by 52.6 s after 36.767 in the new file). Then `cutin.py IN OUT 36.766667 clipA clipB` and
  `cutin.py IN OUT 10.8 clipM`, and `addcues.py` on the two `.srt` files and `site/videos/fast-readable.vtt`
  (shifts 52.6 s and 15.5 s).
- Checked: the inserted spans transcribed with faster-whisper hold only the intended lines.
- The mobile plate was rebuilt (the old one is gone): `plate_mob_raw.png` blurred, with the logo taken from a frame of
  the security scene.
- Not done: the Arabic videos (lines not written, not voiced), and the GPU scene below.

### 1. Safety, the third reason beside "fast" and "readable" (as scripted; the render follows it with a few changes)

**Where.** Desktop: after cue 9, "and C edges ahead of Dovy by about one percent" (ends 0:36.3), before cue 10, "Would
you trust your life savings to code nobody had read?" (0:36.9), so the video goes speed, safety, trust. Mobile: after
cue 4, "ahead of C, Rust, and Python" (ends 0:10.5), before cue 5 (0:10.9). Find the scene boundary by frame in the
file of the day, as `cutin.py` needs; these times are from the videos of 23 December.

**Voice** (`scenes/make_memsafe.py`): `safe-a` and `safe-b` for the desktop (about 26 s and 25 s), `safe-m` for the
mobile (about 13 s). Rewritten on 24 December after the owner's remark that safety must not read as two memory bugs
only: scene A says C and C++ have tools that each team must turn on, scene B says "safety is the language, not a
tool" and names six classes (out of bounds, use after free, null, data race, uninitialized value, integer overflow).

**Shots, desktop, scene A (`safe-a`).** Over the clean plate, two code cards side by side, the left one titled "C".

| At | On screen |
|---|---|
| "Fast usually means unsafe." | Title: "Fast usually means unsafe". The left card types `int seats[4] = {1, 2, 3, 4};` `int seat = 7;` `seats[seat] = 0;` |
| "writes past the end of its array" | Under the card, a row of four memory cells labelled `seats`, then four more labelled "something else". The write lands in the seventh cell, which turns red. A green "compiles" tick stays on the card |
| "about seventy percent" | Two figures come in: "~70%" over "Microsoft, CVEs that are memory safety issues", and "~70%" over "Chromium, high-severity bugs" |
| "The White House, CISA and the NSA" | Three lines, each with its year: "White House, 2024: memory-safe languages for new products", "CISA and FBI, 2025: new critical products in C or C++ are 'dangerous'", "NSA and CISA, 2025: new code in a memory-safe language" |

**Scene B (`safe-b`).** The right card, titled "Dovy", takes the screen.

| At | On screen |
|---|---|
| "Dovy is memory-safe by default." | Title: "Memory-safe by default". The card types `var seats = [1, 2, 3, 4]` and `seats[7] = 0` |
| "stops at the write" | Terminal under the card: `failure: index out of range` and `at main  seats.dovy:3`. The four cells stay green and the others are untouched |
| "none of them compiles" | A checklist grows beside the card, one line per phrase of the voice: "Out-of-bounds write: stopped", "Use after free: cannot be written", "Null: does not compile", "Data race: does not compile", "Uninitialized value: does not compile", "Integer overflow: checked in every build" |
| "a data race" (same moment, in the card) | The card changes to `let account = Account("ada")`, `let first = async { account.balance += 10 }`, `let second = async { account.balance += 20 }`, the two `async` blocks underlined in red, with the compiler's line: "an `async` block can use only what is safe to share between fibers" |
| "no garbage collector and no borrow checker" | Three ticks: "No garbage collector", "No borrow checker", "C and C++ behind `unsafe`". Caption at the bottom: "dovy.cc/safety" |

**Mobile (`safe-m`).** One portrait frame: the C card over the Dovy card, the red cell, then the `failure: index out of
range` line, and the caption "Memory-safe, with no garbage collector".

The programs and the messages are the ones the compiler gives: `tests/conformance/run/index_out_of_range.dovy` and
`tests/conformance/errors/memory_safety.dovy`. The figures and the three documents, with their links, are in
`docs/29-memory-safety.md`. Do not say "more secure than any other language", and do not show Rust, Swift, Java or Go
as unsafe: they are memory-safe too.

### 2. Training on the GPU against PyTorch

**Where.** Right after the memory scene (desktop cue 31, "Training the same models, Dovy needs twelve times less
memory than PyTorch", ends 2:23.5; mobile "Twelve times less memory than PyTorch"). That scene is the CPU suite and
stays as it is: the two must not be merged, because the GPU's memory gain is 3 to 30%, not twelve times.

**Voice** (`scenes/make_gpu.py`): `gpu-a` (desktop, about 15 s), `gpu-m` (mobile, about 6 s).

**Shots.** Title "On the GPU too: Dovy on Metal against PyTorch on MPS". Five pairs of bars grow, seconds per update:

| Task | Dovy | PyTorch | Label |
|---|---:|---:|---|
| Arithmetic (text) | 0.34 s | 0.78 s | 2.3× faster |
| Vocabulary (text) | 0.65 s | 0.55 s | 1.2× slower |
| Speech to text | 0.70 s | 3.14 s | 4.5× faster |
| Audio | 2.09 s | 7.23 s | 3.5× faster |
| Video | 2.32 s | 6.33 s | 2.7× faster |

Then, at "thirty percent less memory", the bars change to peak memory during the updates, in GB: 2.43 against 3.22
(25% less), 3.00 against 3.09 (3%), 2.78 against 3.45 (19%), 4.23 against 5.10 (17%), 4.57 against 6.55 (30%). Small
print: "Apple M5 Pro, same model, batch, seed, data and tokenizer". The vocabulary bar stays on screen: the voice says
"four tasks out of five". These are the figures of `site/genta.html#benchmark`, from the GENTA rewrite's
`benchmarks/2026-12-24-gpu-learning.md` (on a branch of dovy-genta on 24 December: check it
is merged before the video quotes it).

### What rendering needs that the repository does not hold

- `kokoro-v1.0.onnx` and `voices-v1.0.bin` (kokoro-onnx release `model-files-v1.0`), with `kokoro-onnx` 0.4+ on Python 3.12, for the voices.
  On this Mac on 24 December the packages (kokoro-onnx, demucs, faster-whisper) and the demucs and whisper weights are
  in the uv and Hugging Face caches, and the fonts are in an earlier session's scratch folder; only the two Kokoro
  model files are gone.
- Room on the web host: the site is 92 MB of the host's space and uploads through temporary files began to be refused
  on 24 December ("Access failed: Failure", empty `.in.*` files left behind). A longer `presentation.mp4` cannot go up
  beside the old one: upload the videos in place, without the temporary file, or shrink them.
- The clean background plates `plate_clean.png` (desktop) and `plate_mob.png` (mobile), or `scenes/plate.py` run again on the current videos, and the fonts Red Hat Display and Red Hat Mono.
- A `scenes/memsafe.swift` and a `scenes/gpu.swift` that draw the shots above, written after `scenes/security.swift` and `scenes/memory.swift`.
- demucs, to measure the music-only stretches of the current files before `clip.py` loops them, and faster-whisper to check each inserted span afterwards ("Music beds fixed" above says why).
- For the Arabic videos: the lines translated into `../arabic/scenes-*.ar.json` and voiced by Hamed (`../arabic/tools`).
- After the cut: `addcues.py` for the subtitles of all four videos, `site/videos/fast-readable.vtt`, and the copies under `site/videos/`.

## The opening answers its own question (25 December 2026, evening)

The owner: the video opens on "fast but hard to read, or readable and fast?" and then moves to who Dovy is for,
without saying that Dovy gives both. `scenes/answer.swift` and `scenes/make_answer.py` draw and voice the answer:
"Dovy refuses the choice", the Dovy code of the opening on one card, the first rows of the benchmark on another, under
"Readable code. Native speed." as a statement.

- Desktop: 11.8 s (354 frames) in place of the "Meet Dovy" scene, 6.5-15.6 of the crf 20 file; its audience line is
  kept as the last sentence. Mobile: 7.1 s (213 frames) in place of the short benchmark scene, 6.0-10.8.
- The bars are the speed index of the benchmark scene that follows (Dovy 100, C 86, Rust 81, Python 4).
- The desktop file must show 9:59 at most: it now plays 1.092 times faster (9 min 57.7 s); `speed.py` with 1.092.
- Later the same evening the owner had the ray tracer scene and the "C edges ahead by about one percent" line removed
  from the desktop video ("no longer useful", "not a convincing argument"): 25.367-39.467 of the crf 20 file, cut
  with a 0.1 s fade on each side. The file is 638.6 s at normal speed and plays 1.069 times faster (9 min 57.4 s).
  The caveat is still on dovy.cc/#benchmarks.
- Same evening, the "Pages like PHP" scene of the desktop video: only the script demos of dovy.cc run as Dovy pages
  on the shared hosting, so the voice says "The script demos on dovy.cc run this way" (`scenes/make_demos.py`, the
  last 3.1 s of the scene stretched to 3.9 s) and the card's footnote is redrawn by `scenes/footnote.swift` as an
  overlay over the whole scene (this Mac's ffmpeg has no drawtext). 639.4 s at normal speed, played 1.07 times faster.
- 26 December 2026, desktop video. The owner: the first scene sounds faster than the rest, the whole video should have
  one speed, use the time up to 9 min 59.9 s, and "Meet Dovy" is missed. The two opening questions were voiced about
  12% faster than the rest (18 characters a second against 16), so 0-6.5 of the crf 20 file is slowed by 0.89 before
  the single speed-up. The answer scene opens on "Meet Dovy." again, voiced on its own with half a second before
  "It refuses the choice" (`make_answer.py`), and drawn as a heading (`answer.swift`, `sh` shifts the desktop timings
  by 1.32 s); its clip is 13.1 s (393 frames) in place of 6.5-18.3. 640.7 s before the opening is slowed, 641.5 s
  after; the whole plays 1.0697 times faster: 599.7 s. `Dovy-Presentation.1x.srt` already holds the slowed opening.
  The owner then found "and many others" rushed: the audience line is voiced in two parts, the last at speed 0.88
  after 0.28 s; the clip is 404 frames, the file 641.07 s before the opening is slowed, played 1.0703 times faster.

## "Power, clarity or speed? Dovy refuses to choose." (27 December 2026)

The slogan changed (the owner: Dovy "is not just about readability"), and the opening of both videos follows it.

- The two opening slides are drawn by `scenes/opening.swift` and voiced by `scenes/make_opening.py`:
  "Power and speed, but at what cost?" over Rust code, then "Or clarity, with nothing given up?" over the same
  function in Dovy with "No lifetimes. No borrow checker." under it. The owner asked for Rust that is harder to read,
  that shows "the constraints taken into consideration when a developer codes, mainly borrowing", with comments that
  can be read, and for a more readable Dovy version: the Rust names the owner, the one `&mut`, the borrow, the
  lifetime `'a` and the move to the caller in bright comments; the Dovy is two lines. Both compile and print the same
  result. `opening a plate_clean.png outDir 195 30 0 fonts`, `opening m plate_mob.png outDir 180 30 0 fonts`; clips
  of 6.5 s and 6.0 s with the voices at 0.35 and 3.2.
- The answer scene (`scenes/answer.swift`, `scenes/make_answer.py`): "Meet Dovy. Power, clarity, or speed? It refuses
  to choose. Simple to write and easy to read, with the full power of a systems language, and the speed of C." ("low-level language" since 28 December 2026, see the end.) The
  owner: say simple to write as well as easy to read, and powerful, because "when people hear easy they think less
  powerful". Mobile: "Power, clarity, or speed? Dovy refuses to choose. Simple to write, easy to read, and fully
  powerful. First in our benchmark, ahead of C, Rust, and Python." Clips of 17.6 s (528 frames) and 11.5 s (345).
- Cut in with `cutin.py outD15.mp4 outD16.mp4 0-19.966667 clipO clipQ4` and `cutin.py outM11.mp4 outM12.mp4 0-13.1
  clipOM clipQM2` (`cutin.py` now takes a cut at 0). The opening is voiced at the pace of the rest, so it is no longer
  slowed by 0.89. Desktop: 645.2 s at normal speed, played 1.0757 times faster. Mobile: 295.9 s.
- In zsh write `${K}[a]` in a filter graph: `$K[a]` is read as an array subscript and the audio label disappears.

### The same day, third form: the first 30 seconds as one piece

The owner refused the cut above: "the beginning is too fast", "you tried to compress many things in a super short
time", the dilemma was heard twice (the slides asked it and the answer asked it again), the mobile video had no
"Meet Dovy", and "the first 30 sec are the most important". What replaced it, and is the current state:

- `opening.swift` draws three slides in 16.8 s (504 frames), voices from `make_opening.py` at 0.5, 2.6, 5.1 and 12.1:
  the slogan ("Power, clarity, or speed?" / "Dovy refuses to choose.", 4.6 s), the Rust slide ("In Rust, power and
  speed come at a cost.", 7 s: typed in 3.4 s, held 3 s), the Dovy slide ("In Dovy, the same function takes two
  lines.", then "No lifetimes. No borrow checker.").
- `answer.swift` / `make_answer.py`: "Meet Dovy." then what Dovy is, in both formats; it neither asks nor answers the
  question again. Desktop 14.6 s (438 frames), mobile 9.9 s (297 frames), voice at 0.6.
- `cutin.py outD15.mp4 outD16.mp4 0-19.966667 clipO clipQ4` gives 652.5 s, played 1.0879 times faster (599.77 s);
  `cutin.py outM11.mp4 outM12.mp4 0-13.1 clipOM clipQM2` gives 305.1 s. The figures in the section above (factor
  1.0757, 645.2 s, 295.9 s, the two-slide opening and its lines) are superseded.
- A comment placed inside the `lines` dictionary of `make_opening.py` before its comma broke the script once and left
  slides saying "price" over a voice saying "cost": after changing a line, check the transcript against the captions.

### The same day, after the owner's review of the third form

- "After the come at cost there's a long pause... just reduce it": the Rust slide lasts 4.5 s (typed in 2.6 s), the
  opening 14.3 s (429 frames); voices at 0.5, 2.6, 5.1 and 9.4. No spoken line was added.
- The viewer "would think that Rust is putting those constraints for a good reason": the Dovy slide says the safety
  stays. Voice: "In Dovy, the same function takes two lines, and stays fast and memory-safe." On screen:
  "No lifetimes. No borrow checker. No GC." then "Still fast and memory-safe." (the owner's wordings; the README
  states memory safety by default with no garbage collector).
- The mobile benchmark card's link sat on the card's edge: rows 56 apart, small print 32 apart.
- Desktop 650.0 s played 1.0837 times faster (599.8 s); mobile 302.6 s.
- Cartocrypt is one scene (desktop only; the mobile video has none): `scenes/cartocrypt.swift` and
  `make_cartocrypt.py`, 9.6 s (288 frames, voice at 0.6) over a still of the first of the three old scenes
  (`outD15.mp4` at 594.0 s), cut in with `cutin.py outD15.mp4 outD15c.mp4 588.366667-608.2 clipCC.mp4` before the
  opening is cut into `outD15c.mp4`. The owner asked for the stack to be named and listed a UI: Cartocrypt's pages are
  HTML and JavaScript served by its Dovy program, so the fourth chip is "Dashboard server". Desktop 639.77 s, played
  1.0667 times faster.
- The safety scene's Dovy half (`safe-b`, desktop) says "A null value, a data race, or a value read before it is set:
  all of them are stopped by the compiler." (the owner found the list of three badly spoken). The scene keeps its
  780 frames and its voice at 0.5; `memsafe.swift` is retimed to the new voice. Cut in with
  `cutin.py outD15c.mp4 outD15d.mp4 53.633333-79.633333 clipSB.mp4`, then the opening into `outD15d.mp4`.
- While a benchmark runs on the machine, run encodes with `nice -n 15` and `-threads 4`, one at a time.
- The pages reference the videos as `videos/presentation.mp4?v=DATE`: the host lets browsers cache a video for an hour,
  and a file replaced under the same address stalled for the owner at 1:08 (cached pieces of the old file mixed with
  the new one). Change the `?v=` in `site/index.html`, `site/dovy-vs-php.html` and `site/why-dovy.html` whenever a
  video is replaced.
- The ending's sound: in the original ending the music jumped 15-20 dB at "Large ecosystem" and stayed loud to the
  end, in both videos (the owner: "a sound while you say large ecosystem ... it seems strange"). The last seconds'
  sound is rebuilt: frames taken from the master, the three closing lines voiced again with the same words
  (`scenes/make_closing.py`), the usual music bed. Desktop: `cutin.py outD15d.mp4 outD15e.mp4 624.466667-630.833333
  clipE.mp4` (191 frames, voices at 0.79, 3.02, 4.95); mobile: `cutin.py outM11.mp4 outM11e.mp4 285.1-291.5
  clipEM.mp4` (192 frames, voices at 0.58, 2.83, 4.81). The openings are then cut into `outD15e.mp4` and
  `outM11e.mp4`. Check a change of sound with `showspectrumpic`, as was done here.

## The smart compiler in the desktop video (28 December 2026)

The owner asked for the latest strong features in two or three screens, and for an intro that tells of the smart
compiler and keeps every earlier idea. Desktop first; the phone's version follows, below.

- "Meet Dovy" keeps its lines, code card, bars and chips, and gains "And its compiler does more than check types:
  it proves what your code already says." (the owner's choice; "its compiler is smart" was refused),
  then "Then it removes the useless checks, so your program runs faster." (the owner: the slide must show how smart
  the compiler is and that it avoids useless checks), with a card under "All three." (there a second test that is always true is crossed out and marked "useless check":
  `dovy check` warns with `known-condition` on that line and `dovy fix` removes it) (22.2 s, 667 frames, in place of 13.400-27.100). The three
  opening slides are not touched.
- Three scenes after the safety scene (91.567 of the new file, 50.4 s), in place of the savings slide and its two
  questions (83.033-88.767 of the old file), which the owner had removed: "A simple test is a
  proof." (405 frames), "The rule is in the code." (574; the owner missed something after "no
  proof to write by hand": it now ends on "the compiler finds the proof by itself, in every build"), "Proved once. Check gone." (533), which ends on
  "Fewer tests at run time means faster execution." at the owner's request.
- "Modern ideas. One language." keeps its picture, and at "and adds new ideas of its own" a card on the left lists seven
  of them and "… more" (the owner's request). The card comes 0.4 s before those words,
  and the slide stays 1.4 s longer (2.4 s felt like a wait) so that it can be read (162 frames, in place
  of 92.200-96.200; the voice there is the published one). "Hidden costs shown" is `dovy check --costs`, "Deadlocks
  caught early" the lock-order cycle that `dovy check` refuses,
  "Debuggable annotations" the breakpoint on an annotation, shown a little later (the owner found that almost no other
  language offers it). "Tests see private fields" and "Compile-checked SQL" are
  the owner's. The owner refused "Databases kept in sync": the list is for language features.
- "Beyond type checks." is a new scene (437 frames in place of 146.200-152.600; the owner found the circle with three dots
  empty, then a cycle of two classes too easy and its code needless): a map of 11 classes and 20 calls hides one cycle of
  five, which turns red when the voice says that Dovy can spot it. `scenes/locks_map.dovy` is the same map as a program:
  `dovy check` prints the error on screen (the lines of help that name the calls are left out), and passes without
  `Bank.toOrders`.
- "Why Dovy for math and data?" ends on "Jupyter, and many others." with one more chip, "… others" (the owner: the list
  must not feel limited). The whole last sentence is voiced again: 190 frames in place of 175.300-181.167.
- The closing slide gains "Smart compiler." (the owner's request) and is drawn again: 223 frames in place of
  594.333-599.767. The published file showed two frames of an older slide at 594.333; they are gone.
- Checked on main 3de50711: every program on screen compiles, and every message is what `dovy check`,
  `dovy check --facts` and `dovy fix` print (long ones broken over two lines). "None is left in the program" was
  read in the machine code: a `pub fun` that reads `team[0]` of a `Team` has no call to the bounds failure, and the
  same function on a `List<String>` has one. Compare `pub` functions: a private one also takes facts from its callers.
- These scenes are drawn by a page, so they can be made on Linux too, without the Mac: `scenes/smart.html` filmed by
  `scenes/film_smart.mjs` (Playwright), voices by `scenes/make_smart.py`, background by `scenes/plate_smart.py`,
  sound by `scenes/clip_smart.py`. In a work folder that holds `smart.html` and `fonts/` (both Red Hat fonts):

  ```bash
  python make_smart.py MODELS WORK 1.0837
  python plate_smart.py Dovy-Presentation.mp4 WORK/plate_smart.png
  node film_smart.mjs WORK meet          # then proof, needs, gone, ideas, locks, tools, close
  python clip_smart.py WORK/meet clip-meet.mov Dovy-Presentation.mp4 GAPS WORK/smart-meet.wav 0.5
  python cutmulti.py Dovy-Presentation.mp4 OUT.mp4 13.4-27.1=clip-meet.mov 83.033333-96.2=clip-smart.mov \
    146.2-152.6=clip-locks.mov 175.3-181.166667=clip-tools.mov 594.333333-599.766667=clip-close.mov
  (cd WORK && python SCENES/subs_smart.py)      # writes preview.srt
  ```

  `GAPS` are the music-only stretches of the published file: `[[447.1,448.4],[193.15,194.2],[448.4,449.8],
  [197.95,199.05],[207.7,208.8],[462.5,463.6]]`. `clip-smart.mov` is proof, needs, gone and ideas joined with ffmpeg's concat.
  `ideas_smart.py VIDEO WORK plate` before filming `ideas` writes its background, and `ideas_smart.py VIDEO WORK` after
  it makes `WORK/ideas-all`, the frames of `clip-ideas.mov`: the title of the published slide is 10 px higher from the
  slide's first frame. `plate_tools.png` and `plate_tools_end.png` are the published frames at 175.3 and 180.7 s (`tools` has its voice at 0.2 and `locks` at 0.25, not 0.5); the sound of `clip-ideas.mov` has no VOICE and
  `[88.766667,96.15,1]` as its first gap.
- The scenes are cut into the published file, already at its final speed, so the voice is played 1.0837 times faster
  and the pictures are drawn at that pace. The video is 11 min 5 s.
- The model picks its tone by the length of the text: "Meet Dovy." voiced alone was brighter, higher and 2 dB louder
  than the narration, and the owner heard "not the same voice". `make_smart.py` voices such short lines inside a longer
  text and cuts them out (`greeting`, `pair`). Compared with a speaker-recognition model (sherpa-onnx, wespeaker
  ResNet34), the new take is as close to the narrator as the narrator's own clips of that length (0.71 against 0.70;
  0.64 before). Voice every short line this way.
- Cut a take only at a silence of 0.1 s or more (`pair` refuses a shorter one): a cut at 0.06 s fell inside
  "developers" and the owner heard "AI devlo ... pers". A transcript does not show such a cut.
- `film_smart.mjs` waits for the background before the first frame: without it the page is white, and three white frames
  once reached a preview. Look at the first frames of every clip.

### The same in the phone's video

The scenes are `scenes/smart_mobile.html` (1080 x 1920; it shares `smart_common.js` with the desktop's), with shorter
lines: `make_smart.py MODELS WORK 1.0 mobile` (its lines are voiced and cut at normal speed). WORK is a folder of its own, with
`smart_mobile.html`, `smart_common.js` and `fonts/`; `film_smart.mjs` sees it and films for the phone.

| Scene | Where in the published file | Frames |
|---|---|---|
| `more`: the compiler, at the end of "Meet Dovy" | added at 24.200 | 287 |
| `proof`, `needs`, `gone` (joined as `clip-smart.mov`) | added at 39.700 | 337, 390, 364 |
| `ideas`: the hint takes the place of the three ideas | 43.300-47.500 | 168 |
| `locks` | 64.667-67.800 | 392 |
| `tools`: "Jupyter, and many others" | 95.600-98.667 | 123 |
| `close` | 296.633-302.600 (with two frames of an older slide) | 240 |

```bash
python plates_mobile.py presentation-mobile.mp4 WORK
python clip_smart.py WORK/more clip-more.mov presentation-mobile.mp4 GAPS WORK/smart-more.wav 0.4   # locks 0.25, tools 0.35, others 0.5
python cutmulti.py presentation-mobile.mp4 OUT.mp4 24.2=clip-more.mov 39.7=clip-smart.mov 43.3-47.5=clip-ideas.mov \
  64.666667-67.8=clip-locks.mov 95.6-98.666667=clip-tools.mov 296.633333-302.6=clip-close.mov
(cd WORK && python SCENES/subs_mobile.py)    # mobile.srt, and mobile.vtt for site/videos/fast-readable.vtt
```

`GAPS` are `[[7.3,8.6],[86,87.3],[142.6,143.9],[157.4,158.7],[179.8,181],[70.9,72.2],[232.95,234.25]]`; `ideas` has no
VOICE and `[43.3,47.45,1]` first. The video is 6 min 3 s.

The site's copies are made from the full ones: `-c:v libx264 -preset slow -crf 26 -aq-mode 3`,
`-c:a aac -b:a 80k -movflags +faststart`. Do not go above crf 26 or back to `-tune stillimage`: at crf 36 the highlighted
lines of code had visible dark patches while they faded in and out.

Last of all, the whole phone video plays 1.5% faster (the owner, 28 December 2026) and lasts 5 min 57.6 s. The picture is
not encoded again: the same frames play at 30.45 a second, and only the sound is made anew.

```bash
ffmpeg -i ENCODED.mp4 -map 0:v -c copy -video_track_timescale 30000 tb.mp4
ffmpeg -i tb.mp4 -i NORMAL.mp4 -map 0:v -map 1:a -c:v copy \
  -bsf:v "setts=pts=PTS:dts=DTS:duration=DURATION:time_base=1/30450" -video_track_timescale 30450 \
  -af atempo=1.015 -c:a aac -b:a 80k -movflags +faststart OUT.mp4
```

`speed.py IN OUT 1.015` does the `.srt` and the `.vtt`. Without `pts=PTS` in `setts`, the frames play out of order.
The times in the table are those of normal speed.

## The desktop video under ten minutes (28 December 2026)

The owner asked for at most 9 min 59.9 s and gave up the slide "Well documented." and the sentence on the White House,
CISA and the NSA. The rest came from the pauses of the voice, shortened to 0.57 s, and a speed about 3% higher; no
other sentence is left out:

`shorten.py LONG.mp4 LONG.srt SHORT.mp4 SHORT.srt 599.4 0.57 60.9333-67.2 636.8333-648.7`

A complete version, 10 min 15.6 s, leaves out only that sentence and plays 2.2% faster: `615.6333 0.6 60.9333-67.2`.
The complete one is the video of the site and of `videos/Dovy-Presentation.mp4`; the one under ten minutes is for use
outside the site.

Each stretch to skip starts and ends on a change of picture. `shorten.py` cuts sound, picture and subtitles together. Change
the long video (11 min 5 s) first, then run it again; with `-` for both outputs it only prints the figures.

### "Low-level language", and 1% slower (28 December 2026)

The owner found "the full power of a systems language" unclear: "Meet Dovy" now says "the full power of a low-level
language" (the phone's video never said it). The scene is 672 frames, 5 more than before, so everything after it comes
0.167 s later in the long video (11 min 5.2 s), and the stretches to skip move with it. The owner also found the video
played too fast, so both versions play 1% slower:

```bash
shorten.py LONG.mp4 LONG.srt FULL.mp4 FULL.srt 621.8333 0.6 61.1-67.3667                    # 10 min 21.8 s, 1.2% faster than LONG
shorten.py LONG.mp4 LONG.srt SHORT.mp4 SHORT.srt 599.8 0.5 61.1-67.3667 637-648.8667        # 9 min 59.8 s, 1.8% faster
```

The one under ten minutes stays under them because its pauses are 0.5 s, not 0.57 s.

## "and AI agents" said clearly, and the web-services scene 2% faster (31 December 2026)

The owner heard "an AI agents" in "Mark a method as a tool, and AI agents can call it too, over MCP." (both site
videos): "and" lasted 0.14 s with no "d" and ran into "AI" (faster-whisper read "iAgents" and "I agents"). Done in a
cloud session, on the two files under `site/videos/` only; the masters under `videos/` are not changed.

- Voice: Kokoro `af_heart`, speed 1.0, `is_phonemes=True`, the phonemes Kokoro gives for the sentence with the stress
  changed on two words (`ˈænd ˈeɪˈaɪ` for `ænd ˌeɪˈaɪ`):
  `mˈɑːɹk ɐ mˈɛθəd æz ɐ tˈuːl, ˈænd ˈeɪˈaɪ ˈeɪdʒənts kæn kˈɔːl ɪt tˈuː, ˌoʊvɚɹ ˌɛmsˌiːpˈiː.`
  "and" is now about 0.26 s with its "d". Twenty prompts were compared (commas, dashes, "A.I.", "A I", stress marks);
  a comma after "and" is clearer still but 0.15 s longer, too long for the desktop's gap.
- Only "and AI agents can call it too, over MCP." is replaced (from 1.50 s of that file), with the pause before "over"
  cut to 0.20 s (desktop) and 0.22 s (mobile), `atempo` 1.091 (desktop, to end 0.25 s before the next line) and 1.03
  (mobile), at the level of the old voice (+7 to +8 dB on the Kokoro file).
- Bed: demucs `htdemucs --two-stems vocals` on the span of the video itself, its `no_vocals` under the new voice
  (desktop 292.24-295.46, mobile 240.14-243.80, 0.06 s cross-fades). A second demucs pass on that bed gives vocals /
  total 0.14 and 0.09, even over the span and not word-shaped, and faster-whisper hears no word in it.
- Then the owner asked for the web-services scene to play 2% faster. Desktop: frames 8382-9088 (279.400-302.967 s)
  become 693 frames; mobile: frames 7016-7432 (230.411-244.105 s) become 409. Only that stretch is encoded again
  (to the next keyframe in the mobile file), with `-preset slow -crf 28 -x264-params zones=0,100000,b=1.5 -level 5.0`
  so that its SPS and PPS equal the file's own; the parts before and after are copied and joined with the concat
  demuxer. Sound of the scene: `atempo` 1.0202 / 1.0196 with 0.02 s cross-fades, then AAC 72 kbps for the whole file.
- Everything after the scene comes 0.467 s (desktop) and 0.263 s (mobile) earlier: `site/data/dovy-video.vtt` and
  `site/videos/fast-readable.vtt` are shifted the same way, and the pages' `?v=` is `20261231b`. The `.srt` files
  under `videos/` still have the old times.
- Now 9 min 59.3 s (25.3 MB) and 6 min 20.3 s (16.4 MB). Checked with faster-whisper (small.en and medium.en) on the
  final files: "Mark a method as a tool, and AI agents can call it too, over MCP." in both.

### Later the same day: three lines without their stop

The owner asked for no stop before "over MCP" and before "behind the word unsafe", and found "HTTP 2, HTTP 3" right
after "over MCP" confusing. Same method (demucs `no_vocals` of the span as the bed, the new voice at the old voice's
level, 0.04 s cross-fades), on the sound of the files above; the picture is copied and no time moves.

- Both videos: `mˈɑːɹk ɐ mˈɛθəd æz ɐ tˈuːl, ˈænd ˈeɪˈaɪ ˈeɪdʒənts kæn kˈɔːl ɪt tˈuː ˌoʊvɚɹ ˌɛmsˌiːpˈiː.` (phonemes, no
  comma before "over"), from 1.58 s, `atempo` 1.07 (desktop, 292.08-295.00) and 1.03 (mobile, 240.12-243.15).
- Desktop, the next line: "OpenAPI is built in, like HTTP 2 and HTTP 3, and typed clients are checked when you
  compile." (text prompt, `atempo` 1.112, 295.20-302.10) for "HTTP 2, HTTP 3 and OpenAPI are built in, ...". The
  picture of that stretch does not change, so nothing else moved.
- Desktop, 83.42-87.10: "All of it with no garbage collector and no borrow checker, and your C and C++ libraries stay
  behind the word unsafe." (text prompt), from 3.53 s. Without the comma Kokoro stops before "stay" instead; those
  0.20 s of silence (5.90-6.10) are cut out, then `atempo` 1.087.
- Subtitles: the three cues of `site/data/dovy-video.vtt` and one of `site/videos/fast-readable.vtt` have the new
  words; `?v=20261231c`. Sizes unchanged (25.3 and 16.4 MB).

### Each protocol lights up while it is named

Only the MCP box had a tint while its line was spoken. The other boxes of the web-services scene now get the same
tint (their border colour at 12.5%, rounded, 0.25 s fades on the desktop and 0.15 s on the phone) while the voice
names them. Times in the published files:

- Desktop: REST 282.30-284.05, GraphQL 284.20-286.15, gRPC 286.60-288.55, WebSockets · SSE 288.70-290.60, OpenAPI
  295.30-297.00 and again 300.05-302.10 ("typed clients"), HTTP/2 · HTTP/3 297.10-299.95.
- Mobile: REST 232.98-233.60, GraphQL 233.62-234.56, gRPC 234.60-235.42, WebSockets · SSE 235.45-236.25, OpenAPI
  236.30-238.45. Its HTTP/2 · HTTP/3 box is never named and stays as it is.

The scene is encoded again from the files of commit `d8dd61f` (2% faster and the tints in one pass: PNG patches with
`fade ... alpha=1` and `overlay ... enable=between(t,a,b)`), with the same x264 settings as above, and joined between
the copied parts. The sound is the one of the entry above; the pages' videos are `?v=20261231d`.

### MCP is named right after gRPC (desktop)

The owner asked for MCP after gRPC, the order of the boxes on screen (REST, GraphQL, gRPC, MCP, then WebSockets · SSE,
OpenAPI, HTTP/2 · HTTP/3). In the desktop video the voice now says: "... gRPC from your proto files," 286.64-288.38,
"Mark a method as a tool, and AI agents can call it too over MCP." 288.70-292.98 (the phoneme prompt above, whole
line, `atempo` 1.09), "WebSockets, and server-sent events." 293.28-295.04 (voiced alone from that text, `atempo`
1.10), then the OpenAPI line as before. Bed: demucs `no_vocals` of 288.52-295.14.

Picture: the `@Tool(...)` annotation in the code and the tint of the MCP box come 3.2 s earlier (the code panel and
the MCP box are taken from later frames of the same scene: frame i shows i+96 from 288.3, holds frame 462 from 291.6,
then i+71 from 292.9), and WebSockets · SSE is tinted 293.35-295.15. Nothing else moves and the length is the same;
`site/data/dovy-video.vtt` has the three cues in the new order, `?v=20261231e`.

The phone's video is not changed: its sentence lists "REST, GraphQL, gRPC, WebSockets, and generated OpenAPI docs"
in one breath and its MCP box is the last one on screen.

### OpenAPI with its typed clients, then HTTP 2 and HTTP 3 (desktop)

"OpenAPI is built in, like HTTP 2 and HTTP 3, and typed clients are checked when you compile." went from OpenAPI to
HTTP and back to OpenAPI's typed clients, and so did the tints. It is now "OpenAPI is built in, and typed clients are
checked when you compile. So are HTTP 2 and HTTP 3." (text prompt, 0.17 s of its pause removed, `atempo` 1.101,
295.22-302.08; bed: demucs `no_vocals` of 295.14-302.32). Tints: OpenAPI 295.25-299.15, HTTP/2 · HTTP/3
299.35-302.20. Two cues in `site/data/dovy-video.vtt`; `?v=20261231f`.

### "a low-level system language" (desktop)

The owner asked for "low-level system language" in place of "low-level language" in "Meet Dovy". Voice: "Simple to
write and easy to read, with the full power of a low-level system language, and the speed of C." (text prompt, 0.10 s
and 0.06 s of its two pauses removed, `atempo` 1.111, 13.55-18.98; bed: demucs `no_vocals` of 13.36-19.10). The
caption drawn in the picture said the old words: frames 410-577 get a patch at (200, 885) with the two new lines in
Red Hat Display 450 at 38 px (the size and weight that reproduce the old caption), colour (231, 240, 255) on the box's
(6, 16, 34); the GOP of frames 366-615 is encoded again from the file of commit `d8dd61f` and joined between copied
parts. Cue 6 of `site/data/dovy-video.vtt` has the new words; `?v=20261231g`. The `.srt` and the scene sources under
`videos/` still say "low-level language".

### The new lines at the level of the others

The owner heard the new lines quieter, and they were: -14.4 to -16.7 LUFS against -11 to -12.5 for the lines around
them. Their gain had been set from the demucs `vocals` of the old line, which reads several dB low, and without the
limiter of `clip.py`. Rule from now on: set a new line's level in the mix, not from a separated voice.

- Each new voice: `volume=G dB, alimiter=limit=0.89:attack=5:release=50:level=false`, with G adjusted until the mixed
  line (pyloudnorm, 0.4 s blocks) reads the median of the untouched lines around it: -11.7 LUFS, G = +7.8 to +8.0 dB
  on the desktop, +8.6 dB on the phone (its MCP line).
- Then every phrase of both files was measured (speech found by level, 183 and 113 phrases): all within 2 dB of the
  median (-11.8 and -11.7 LUFS) but one short phrase in each (314.04-315.08 desktop, 335.96-337.32 mobile, +2.3 and
  +2.1 dB), lowered by 1.6 and 1.5 dB. Checked again on the published files: nothing beyond 2 dB.
- Picture untouched; videos `?v=20261231h`.

## Benchmark of 1 January 2027 (2 Jan 2027)

The site's two presentation videos show the benchmark of 38 programs in 12 languages, on the code 0.5.8 is made
from (`bench/README.md`: Dovy 100, C 93, Rust 87). Desktop: the small chart at 0:12 and the benchmark scene at
0:57.6, with a new line in the narrator's voice ("We tested thirty-eight programs across twelve languages. Dovy
came first overall, ahead of C and Rust."). The line at 0:13 ends "and faster than C". Mobile: the chart at 0:16. Only those key-frame groups were encoded
again; every other frame is the one of the earlier video. `videos/Dovy-Presentation.mp4`, the long version
and `videos/presentation-mobile.mp4` have the same scenes; the Arabic versions still have the earlier figures.
