import numpy as np, soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# One scene for both PyTorch comparisons: the small models on the CPU (memory), then GENTA on the GPU (time, memory).
# The question is voiced on its own, then a short silence, then the answer. Written as two short questions, the
# second one a fragment, its pitch ends about 2 semitones above the voice's median; as one long "why" question it
# ended flat and the owner heard a machine. (Measured on the wav files: no one listened to them.)
lines = {
 "ai-a": ("But why would someone rewrite a whole model? From PyTorch, to Dovy AI?",
          "Simple: faster training, and less memory. On the CPU, for instance, the same small models need twelve times less memory than PyTorch on average, and up to eighteen times less, with no warm-up. And on the GPU, Genta, a research general-purpose AI model, trains two to four and a half times faster on four tasks out of five, with up to thirty percent less memory."),
 "ai-m": ("But why would someone rewrite a model? From PyTorch, to Dovy AI?",
          "Simple: faster training, and less memory. On the CPU, for instance, twelve times less memory on average, and no warm-up. On the GPU, Genta, a research general-purpose AI model, trains up to four and a half times faster, with up to thirty percent less memory."),
}
for name, (question, answer) in lines.items():
    q, r = k.create(question, voice="af_heart", speed=1.0, lang="en-us")
    a, r = k.create(answer, voice="af_heart", speed=1.0, lang="en-us")
    # On mobile the pause is longer: the Dovy code must stay on screen a second before the charts come.
    pause = 0.35
    s = np.concatenate([q, np.zeros(int(pause * r), dtype=q.dtype), a])
    sf.write(f"{name}.wav", s, r); print(name, round(len(q)/r, 2), round(len(s)/r, 2))
