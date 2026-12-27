import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# The opening of both videos, written as one piece on 27 December 2026 after the owner refused two patched cuts
# ("the first 10 sec of the video are the most important"; "you tried to compress many things in a super short time";
# the dilemma was heard twice). One idea a slide, said once, each with time to be read:
#   1. the slogan, whole: the question and Dovy's answer (4.5 s);
#   2. what power and speed cost in Rust, the constraints lit one by one (7 s);
#   3. the same function in Dovy, with nothing given up (5 s);
# then the "Meet Dovy" scene (`make_answer.py`), which no longer asks or answers the question again.
# Each sentence is voiced on its own, so the question rises as one and the pauses are set here.
lines = {
 "open-q": "Power, clarity, or speed?",
 "open-a": "Dovy refuses to choose.",
 "open-rust": "In Rust, power and speed come at a cost.",
 # The owner: the viewer must know that the compiler still gives what Rust gives, without those rules. Dovy is
 # memory-safe by default (README, docs/29-memory-safety.md), so the line says so.
 "open-dovy": "In Dovy, the same function takes two lines, and stays fast and memory-safe.",   # the owner's wording: "Still fast and memory-safe.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
