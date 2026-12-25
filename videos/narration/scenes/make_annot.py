import numpy as np, soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# The annotations scene (the owner's requests of 25 and 26 December 2026): Lombok's equivalents, and debugging into
# the code an annotation generates. The owner: "a user expect the ide to enter the implementation code and see the
# variable affectation, this is what interest people, not the dovy expand". Every claim was run, on the compiler of
# Dovy 0.5.2 (the first with the generated file; publish the scene with that release):
# - @Data and @Builder on a class: ==, show, copy and builder() work. Dovy has no @Getter or @Setter (spec 13.8).
# - A breakpoint on the line of `@Builder` stops in the members written for it, shown in `NAME.generated.dovy`
#   (lldb and lldb-dap, `debugger.rs`). Stepping in `build()` goes 12, 13, 16, 17, 20 with `__v_id` and `__v_name`
#   visible; stepping out returns to `main` in the program's file, line 6.
# - `==` and `hash` of @Data have no Dovy code and cannot be stepped: the scene steps the builder, not them.
lines = {
 "annot-a": ("Tired of writing getters, setters and equals? Or of guessing what an annotation generated?",
             "Dovy reads fields directly: no getters, no setters. The Data annotation gives a class equality, hashing, printing and copy. Builder adds a builder. And nothing is hidden: put a breakpoint on the annotation, and the debugger opens the code it generated. Step through it line by line, watch the variables, then step out, back to your own file."),
 "annot-m": ("Tired of writing getters, setters and equals?",
             "Dovy needs no getters, and the Data annotation writes the rest. Put a breakpoint on an annotation, and the debugger steps through the code it generated, line by line."),
}
for name, (question, answer) in lines.items():
    q, r = k.create(question, voice="af_heart", speed=1.0, lang="en-us")
    a, r = k.create(answer, voice="af_heart", speed=1.0, lang="en-us")
    s = np.concatenate([q, np.zeros(int(0.35 * r), dtype=q.dtype), a])
    sf.write(f"{name}.wav", s, r); print(name, round(len(q)/r, 2), round(len(s)/r, 2))
