import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
t = "Dovy brings together the best ideas from modern languages, leaves out their drawbacks, and adds new ideas of its own."
s, r = k.create(t, voice="af_heart", speed=1.0, lang="en-us"); sf.write("ideas.wav", s, r); print(round(len(s)/r,2))
