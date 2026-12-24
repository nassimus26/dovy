import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
lines = {
 "safe-a": "Fast usually means unsafe. In C, this line writes past the end of its array, and the program runs on with corrupted memory. Bugs like this one are about seventy percent of the serious vulnerabilities that Microsoft and Chromium report. The White House, CISA and the NSA now ask that new software be written in memory-safe languages.",
 "safe-b": "Dovy is memory-safe by default. The same mistake stops at the write, and nothing else is touched. A use after free cannot be written, and a data race does not compile. There is no garbage collector and no borrow checker, and your C libraries stay, behind the word unsafe.",
 "safe-m": "Fast usually means unsafe: in C, this write corrupts memory. In Dovy it stops cleanly, and a data race does not compile. Memory-safe, with no garbage collector.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
