import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
lines = {
 "monitor-a": "See inside a running program. Dovy monitor attaches to any Dovy program, with no restart and no agent, and shows its memory, fibers and slowest code, live, in the terminal or in the browser.",
 "monitor-b": "Every program publishes its metrics in the Prometheus format. And your tests check time, allocations and memory, so a slowdown fails the build.",
 "monitor-m": "See inside a running program: Dovy monitor shows memory, fibers and the slowest code, live. And tests check speed and memory.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
