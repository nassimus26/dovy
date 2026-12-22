import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
lines = {
    "reference": "Class members are private by default.",
    "tests-private": "And your tests can still read, set and mock any field or method, even private ones.",
    "no-async": "No async or await needed: any function can block, and only its fiber waits.",
    "ui-tests": "Its tests drive the real app like a person: they click, type and scroll.",
}
for name, text in lines.items():
    samples, rate = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", samples, rate)
    print(name, round(len(samples) / rate, 2), rate)
