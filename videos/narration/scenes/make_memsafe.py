import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# 27 December 2026: the owner found the list of three badly spoken and asked for "A null value, a data race, or ...
# all of them ...".
lines = {
 "safe-a": "Fast usually means unsafe. In C, this line writes past the end of its array, and the program runs on with corrupted memory. Bugs like this one are about seventy percent of the serious vulnerabilities that Microsoft and Chromium report. C and C++ have tools against them, but every team must choose to turn them on. So the White House, CISA and the NSA ask that new software be written in memory-safe languages.",
 "safe-b": "In Dovy, safety is the language, not a tool. The same mistake stops at the write, and nothing else is touched. A use after free cannot be written. A null value, a data race, or a value read before it is set: all of them are stopped by the compiler. Integer overflow is checked in every build. All of it with no garbage collector and no borrow checker, and your C and C++ libraries stay, behind the word unsafe.",
 "safe-m": "Fast usually means unsafe: in C, this write corrupts memory. In Dovy it stops cleanly. Null errors and data races do not compile, and overflow is always checked. Safe by default, with no garbage collector.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
