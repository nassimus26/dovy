import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
lines = {
 "gpu-a": "On the GPU too. One model that learns text, speech, audio and video trains two to four and a half times faster in Dovy than in PyTorch, on the same Apple chip, on four tasks out of five, and it needs up to thirty percent less memory.",
 "gpu-m": "On the GPU, up to four and a half times faster than PyTorch, with up to thirty percent less memory.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
