import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# The answer to the opening question (the owner's remark of 25 December 2026: the video asks "fast but hard to read,
# or readable and fast?" and then moves on to who Dovy is for, without saying that Dovy gives both). On the desktop
# video this replaces the "Meet Dovy" scene and keeps its audience line; on the mobile one it replaces the short
# benchmark scene and keeps its ranking. The owner missed "Meet Dovy" ("i like it a lot"), so the desktop line
# opens on it again. "As fast as C" is the benchmark of the next scene: Dovy first overall, and
# C ahead by about one percent once three library-heavy tests are dropped.
lines = {
 "answer-a": "It refuses the choice. It reads like a high-level language, and runs as fast as C. Built for mathematicians, data scientists, AI developers, and many others.",
 "answer-m": "Dovy refuses the choice. Readable code, and first in our benchmark, ahead of C, Rust, and Python.",
}
import numpy as np
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    if name == "answer-a":
        # "Meet Dovy." is voiced on its own and given half a second before the rest, so it is heard as a greeting.
        m, _ = k.create("Meet Dovy.", voice="af_heart", speed=1.0, lang="en-us")
        print("meet", round(len(m)/r, 2))
        # The owner found "and many others" rushed at the end of one long sentence: the audience line is voiced in
        # two parts, the last one a little slower, with a short breath between them.
        s, _ = k.create("It refuses the choice. It reads like a high-level language, and runs as fast as C.", voice="af_heart", speed=1.0, lang="en-us")
        w, _ = k.create("Built for mathematicians, data scientists, AI developers,", voice="af_heart", speed=1.0, lang="en-us")
        o, _ = k.create("and many others.", voice="af_heart", speed=0.88, lang="en-us")
        z = lambda t: np.zeros(int(t * r), dtype=s.dtype)
        print("parts", [round(len(x)/r, 2) for x in (m, s, w, o)])
        s = np.concatenate([m, z(0.5), s, z(0.45), w, z(0.28), o])
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
