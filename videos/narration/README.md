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
