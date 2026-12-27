import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# The three closing lines, voiced again on 27 December 2026 so that the last seconds' sound could be rebuilt: in the
# original ending the music jumped about 15-20 dB at "Large ecosystem" and stayed loud to the end (the owner: "why
# we hear a sound while you say large ecosystem at the end, it seems strange"). The words are unchanged.
for name, text in {"close-1": "Readable code. Native speed.", "close-2": "Large ecosystem.", "close-3": "Try Dovy."}.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
