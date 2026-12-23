import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
lines = {
 "val-a": "Validation is part of the language. Put constraints like Email, Length or Range on your fields, and every value is checked when it is built, decoded from JSON, or received by a controller.",
 "val-b": "Bad input never reaches your code: the caller gets one answer that lists every problem, field by field. Lists and nested values are checked too, and you can write your own constraints.",
 "val-m": "Validation is built in: constraints on your fields, checked when a value is built or received, with every problem listed, field by field.",
 "size-a": "And a simple program, with no web server, is a file of about one megabyte.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
