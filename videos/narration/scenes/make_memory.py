import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
lines = {
 "mem-a": "Training the same models, Dovy needs twelve times less memory than PyTorch on average, and up to eighteen times less, with no warm-up: each model is one small native executable.",
 "mem-m": "Twelve times less memory than PyTorch on average, and no warm-up.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
