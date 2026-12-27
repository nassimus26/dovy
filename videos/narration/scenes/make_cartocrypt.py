import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
# Cartocrypt, one scene instead of three (the owner, 27 December 2026: "Cartocrypt deserves just one scene, the first
# one", naming the stack "like you did for built for mathematicians..."). The owner listed backend, machine learning
# and AI, database and UI. Cartocrypt's pages are HTML and JavaScript served by its Dovy program (src/hub/web), so the
# fourth item is said as the server behind the dashboard, which is Dovy, and not as a UI written in Dovy.
s, r = k.create("Cartocrypt's whole stack is built on Dovy: the backend, the machine learning and AI, "
                "the database, and the server behind its dashboard.", voice="af_heart", speed=1.0, lang="en-us")
sf.write("cartocrypt.wav", s, r); print("cartocrypt", round(len(s)/r, 2))
