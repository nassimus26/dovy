import numpy as np, soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# The annotations scene (the owner's request of 25 December 2026): Lombok's equivalents, and how the code an
# annotation generates is seen and debugged. Every claim was run on Dovy 0.5.1:
# - @Data and @Builder on a class: ==, show, copy and builder() work. Dovy has no @Getter or @Setter (spec 13.8).
# - `dovy expand` prints the members a hand-written annotation generates with `quote`. It prints nothing for the
#   built-in @Data and @Builder, so the voice says "your own annotation".
# - In lldb a breakpoint on the generated method hits and the method is in the call stack by name. Every line of it
#   maps to the line of the annotation's use, so stepping line by line inside it is NOT possible: never say it is.
lines = {
 "annot-a": ("Tired of writing getters, setters and equals? Or of guessing what an annotation generated?",
             "Dovy reads fields directly: no getters, no setters. The Data annotation gives a class equality, hashing, printing and copy. Builder adds a builder. And when you write your own annotation, nothing is hidden: the Dovy expand command prints the code it generates, and the debugger stops in it, by name."),
 "annot-m": ("Tired of writing getters, setters and equals?",
             "Dovy needs no getters, and the Data annotation writes the rest. Dovy expand prints what your own annotations generate, and the debugger stops in it."),
}
for name, (question, answer) in lines.items():
    q, r = k.create(question, voice="af_heart", speed=1.0, lang="en-us")
    a, r = k.create(answer, voice="af_heart", speed=1.0, lang="en-us")
    s = np.concatenate([q, np.zeros(int(0.35 * r), dtype=q.dtype), a])
    sf.write(f"{name}.wav", s, r); print(name, round(len(q)/r, 2), round(len(s)/r, 2))
