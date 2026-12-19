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
