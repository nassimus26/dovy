import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
t = "Dovy and all it builds are one static file. It runs on Alpine, the smallest Linux image, or even in an empty container."
s, r = k.create(t, voice="af_heart", speed=1.0, lang="en-us"); sf.write("alpine-m.wav", s, r); print(round(len(s)/r,2))
