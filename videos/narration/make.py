#!/usr/bin/env python3
"""Generate Dovy presentation narration lines with Kokoro TTS.

Voice af_heart, lang code 'a' (American English), speed 1.0, 24 kHz mono.
One WAV per line, written next to this script; no silence is added beyond
what Kokoro produces.
"""
import os

import numpy as np
import soundfile as sf
from kokoro import KPipeline

VOICE = "af_heart"
LANG = "a"
SPEED = 1.0
RATE = 24000

LINES = {
    "tests-private.wav": "And your tests can still read, set and mock any field or method, even private ones.",
    "no-async.wav": "No async or await needed: any function can block, and only its fiber waits.",
    "ui-tests.wav": "Its tests drive the real app like a person: they click, type and scroll, so whole scenarios run on their own.",
    "ui-tests-short.wav": "Its tests click, type and scroll through the real app, like a person.",
    "reference.wav": "Class members are private by default.",
}


def main():
    out_dir = os.path.dirname(os.path.abspath(__file__))
    pipeline = KPipeline(lang_code=LANG)
    for name, text in LINES.items():
        chunks = [audio.numpy() if hasattr(audio, "numpy") else np.asarray(audio)
                  for _, _, audio in pipeline(text, voice=VOICE, speed=SPEED)]
        audio = np.concatenate(chunks)
        path = os.path.join(out_dir, name)
        sf.write(path, audio, RATE, subtype="PCM_16")
        print(f"{name}: {len(audio) / RATE:.2f} s  ({len(chunks)} chunk(s))")


if __name__ == "__main__":
    main()
