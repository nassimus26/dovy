import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# One scene for both PyTorch comparisons: the small models on the CPU (memory), then GENTA on the GPU (time, memory).
lines = {
 "ai-a": "But why would anyone rewrite a whole model from PyTorch to Dovy AI? Simple: less memory, and faster training. On the CPU, the same small models need twelve times less memory than PyTorch on average, and up to eighteen times less, with no warm-up. And on the GPU, Genta, a model that learns text, speech, audio and video, trains two to four and a half times faster on four tasks out of five, with up to thirty percent less memory.",
 "ai-m": "Why rewrite a model from PyTorch to Dovy AI? On the CPU, twelve times less memory on average, and no warm-up. On the GPU, Genta trains up to four and a half times faster, with up to thirty percent less memory.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
