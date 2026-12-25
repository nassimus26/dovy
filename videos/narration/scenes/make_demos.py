import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# The last sentence of the "Pages like PHP" scene of the desktop video. It said "dovy.cc runs this way"; the owner
# (25 December 2026): only the script demos of dovy.cc run as Dovy pages on the shared hosting, so say that.
s, r = k.create("The script demos on dovy dot C C run this way.", voice="af_heart", speed=1.0, lang="en-us")
sf.write("demos-a.wav", s, r); print(round(len(s)/r, 2))
