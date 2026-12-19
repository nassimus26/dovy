# Narration lines (Kokoro TTS)

New narration lines for the Dovy presentation videos, in the same voice as the
existing narration.

## Settings

- Model: Kokoro-82M (`hexgrad/Kokoro-82M`, downloaded by the `kokoro` package)
- Voice: `af_heart`
- Lang code: `a` (American English)
- Speed: 1.0
- Output: 24 kHz, mono, 16-bit PCM WAV
- No silence added beyond what Kokoro produces; each line came out as a single chunk

## Lines

| File | Duration | Text |
|---|---|---|
| `tests-private.wav` | 5.575 s | And your tests can still read, set and mock any field or method, even private ones. |
| `no-async.wav` | 5.300 s | No async or await needed: any function can block, and only its fiber waits. |
| `ui-tests.wav` | 7.150 s | Its tests drive the real app like a person: they click, type and scroll, so whole scenarios run on their own. |
| `ui-tests-short.wav` | 4.375 s | Its tests click, type and scroll through the real app, like a person. |
| `reference.wav` | 2.600 s | Class members are private by default. (existing line, for matching loudness and pace) |

## Command

Python 3.12 (Python 3.13 failed to build one of Kokoro's dependencies):

```bash
apt-get install -y espeak-ng
uv venv -p python3.12 kenv
uv pip install -p kenv/bin/python kokoro soundfile "torch==2.8.*" \
  "en_core_web_sm @ https://github.com/explosion/spacy-models/releases/download/en_core_web_sm-3.8.0/en_core_web_sm-3.8.0-py3-none-any.whl"
HF_HUB_DISABLE_XET=1 kenv/bin/python videos/narration/make.py
```

`torch` is pinned below 2.9 because torch 2.16 no longer has `torch.jit.script`,
which a spaCy plugin pulled in by misaki still uses. `HF_HUB_DISABLE_XET=1`
is only needed behind a proxy that blocks Hugging Face's Xet host.

## Package versions

kokoro 0.9.4, misaki 0.9.4, torch 2.8.0 (CPU run), soundfile 0.14.0,
numpy 2.5.5, spacy 3.8.21, en_core_web_sm 3.8.0, espeak-ng 1.51.
