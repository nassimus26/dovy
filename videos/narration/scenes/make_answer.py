import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# The answer to the opening question (the owner's remark of 25 December 2026: the video asks "fast but hard to read,
# or readable and fast?" and then moves on to who Dovy is for, without saying that Dovy gives both). On the desktop
# video this replaces the "Meet Dovy" scene and keeps its audience line; on the mobile one it replaces the short
# benchmark scene and keeps its ranking. "As fast as C" is the benchmark of the next scene: Dovy first overall, and
# C ahead by about one percent once three library-heavy tests are dropped.
lines = {
 "answer-a": "Dovy refuses the choice. It reads like a high-level language, and runs as fast as C. Built for mathematicians, data scientists, AI developers, and many others.",
 "answer-m": "Dovy refuses the choice. Readable code, and first in our benchmark, ahead of C, Rust, and Python.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
