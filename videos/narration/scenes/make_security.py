import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
lines = {
 "sec-a": "Security is built in too. Sign people in with sessions, tokens, Google or your company's login, passkeys or API keys, and put a rule on every route: a role, or a check that the caller owns the data.",
 "sec-b": "A route without a rule does not compile, so a new endpoint is never public by accident. And CSRF protection, CORS and security headers are on by default.",
 "sec-m": "Security is built in: sign-in, roles and ownership rules. And a route without a rule does not compile.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
