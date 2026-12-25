import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
lines = {
 "gpu-a": "But why would anyone rewrite a whole model from PyTorch to Dovy AI? Simple: faster training, and a lower memory peak. Take Genta, a model that learns text, speech, audio and video. Rewritten in Dovy AI and measured on the same Apple GPU, one training update runs two to four and a half times faster on four tasks out of five, and its memory peak is up to thirty percent lower.",
 "gpu-m": "Why rewrite a model from PyTorch to Dovy AI? Faster training, and a lower memory peak. Genta, rewritten, trains up to four and a half times faster on the same GPU, with up to thirty percent less memory.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
