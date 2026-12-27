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
 "answer-a": "Power, clarity, or speed? It refuses to choose. Simple to write and easy to read, with the full power of a systems language, and the speed of C. Built for mathematicians, data scientists, AI developers, and many others.",
 "answer-m": "Power, clarity, or speed? Dovy refuses to choose. Simple to write, easy to read, and fully powerful. First in our benchmark, ahead of C, Rust, and Python.",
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
        # 27 December 2026: the slogan became "Power, clarity or speed? Dovy refuses to choose." (the owner: Dovy is
        # not only about readability), so the answer asks the three-way question and gives all three. The question
        # is voiced on its own so that it rises like one.
        q, _ = k.create("Power, clarity, or speed?", voice="af_heart", speed=1.0, lang="en-us")
        c, _ = k.create("It refuses to choose.", voice="af_heart", speed=1.0, lang="en-us")
        # The owner, later that day: say that Dovy is simple to write as well as easy to read, and no less powerful
        # for it ("when people hear easy they think less powerful").
        b, _ = k.create("Simple to write and easy to read, with the full power of a systems language, and the speed of C.", voice="af_heart", speed=1.0, lang="en-us")
        # The owner found the first cut "too fast", many things pressed into a short time: each sentence now has
        # air after it (0.55 s after the question, 0.7 s after the answer and after the line that follows).
        # The owner then heard the dilemma twice (the two slides ask it, and the answer asked "Power, clarity, or
        # speed?" again): the answer no longer asks; the headline shows the slogan's question while the voice answers.
        # Last: the slogan, question and answer, is the first slide of the video (`make_opening.py`), so this scene
        # goes from "Meet Dovy." straight to what Dovy is.
        s = b
        print("question parts", [round(len(x)/r, 2) for x in (q, c, b)])
        w, _ = k.create("Built for mathematicians, data scientists, AI developers,", voice="af_heart", speed=1.0, lang="en-us")
        o, _ = k.create("and many others.", voice="af_heart", speed=0.88, lang="en-us")
        z = lambda t: np.zeros(int(t * r), dtype=s.dtype)
        print("parts", [round(len(x)/r, 2) for x in (m, s, w, o)])
        s = np.concatenate([m, z(0.7), s, z(0.7), w, z(0.28), o])
    if name == "answer-m":
        q, _ = k.create("Power, clarity, or speed?", voice="af_heart", speed=1.0, lang="en-us")
        c, _ = k.create("Dovy refuses to choose.", voice="af_heart", speed=1.0, lang="en-us")
        b, _ = k.create("Simple to write, easy to read, and fully powerful. First in our benchmark, ahead of C, Rust, and Python.", voice="af_heart", speed=1.0, lang="en-us")
        z = lambda t: np.zeros(int(t * r), dtype=q.dtype)
        print("mobile parts", [round(len(x)/r, 2) for x in (q, c, b)])
        b1, _ = k.create("Simple to write, easy to read, and fully powerful.", voice="af_heart", speed=1.0, lang="en-us")
        b2, _ = k.create("First in our benchmark, ahead of C, Rust, and Python.", voice="af_heart", speed=1.0, lang="en-us")
        # The owner: "the mobile one has no meet dovy". It opens as the desktop one does.
        m, _ = k.create("Meet Dovy.", voice="af_heart", speed=1.0, lang="en-us")
        c, _ = k.create("It refuses to choose.", voice="af_heart", speed=1.0, lang="en-us")
        s = np.concatenate([m, z(0.7), b1, z(0.6), b2])
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
