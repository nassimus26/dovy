import numpy as np, soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# The math and data science scene, as a question and its reasons (the owner's request of 25 December 2026). The
# question is voiced on its own, in two short questions, as in make_gpu.py. Every reason is one the docs state:
# docs/13-ai-and-numbers.md (matrices, `@`, statistics, compiled ahead of time) and docs/23-data-science-libraries.md
# (cells and scripts checked when they compile; NumPy, pandas, SciPy, matplotlib and a Jupyter kernel).
lines = {
 "math-a": ("So why should a mathematician use Dovy? Or a data scientist?",
            "Because the math reads like the math: matrices, operators and statistics. Because it runs at native speed, loops included. Because every notebook cell is type-checked before it runs. And because you keep your tools: NumPy, pandas, SciPy, matplotlib and Jupyter."),
 "math-m": ("Why should a mathematician use Dovy? Or a data scientist?",
            "Math that reads like math, at native speed, checked before it runs. And you keep pandas, plots and Jupyter."),
}
for name, (question, answer) in lines.items():
    q, r = k.create(question, voice="af_heart", speed=1.0, lang="en-us")
    a, r = k.create(answer, voice="af_heart", speed=1.0, lang="en-us")
    s = np.concatenate([q, np.zeros(int(0.35 * r), dtype=q.dtype), a])
    sf.write(f"{name}.wav", s, r); print(name, round(len(q)/r, 2), round(len(s)/r, 2))
