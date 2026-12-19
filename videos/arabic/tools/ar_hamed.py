"""ar_hamed.py lines.json outDir [key ...]: Hamed voices each line, English terms included. No Arabic voice
says "Dovy" (they all say "Duffy"), so that word is said by Brian and converted into Hamed's own voice with
the OpenVoice tone converter (names/*.wav), then matched in loudness: one voice throughout."""
import asyncio, json, re, sys, subprocess, edge_tts, numpy as np, soundfile as sf, io
src, out = sys.argv[1], sys.argv[2]
lines = json.load(open(src)); only = sys.argv[3:]
AR, EN = "ar-SA-HamedNeural", "en-US-BrianMultilingualNeural"
EN_PITCH = "-4Hz"   # Brian is 123 Hz, Hamed 119 Hz
PAUSE = 0.06; SR = 48000
latin = re.compile(r"[A-Za-z]")
import os
ONLY = re.compile(r"(?i)dovy")
def prep(t):  # detach Arabic one-letter prefixes from English words: "وDovy" -> "و Dovy"
    return re.sub(r"(?<![\u0600-\u06FF])([\u0648\u0628\u0644\u0643\u0641])(?=[A-Za-z])", r"\1 ", re.sub(r"(\u0627\u0644\u0640)\s*(?=[A-Za-z])", r"\1 ", t))
def decode(mp3):
    r = subprocess.run(["ffmpeg", "-v", "error", "-i", "pipe:0", "-f", "f32le", "-ac", "1", "-ar", str(SR), "pipe:1"], input=mp3, capture_output=True, check=True)
    return np.frombuffer(r.stdout, np.float32).copy()
def trim(x, th=10 ** (-45 / 20)):
    idx = np.nonzero(np.abs(x) > th)[0]
    return x[idx[0]: idx[-1] + 1] if len(idx) else x
def bright(x):  # Hamed sounds a little brighter: +2.5 dB above 3 kHz
    r = subprocess.run(["ffmpeg", "-v", "error", "-f", "f32le", "-ar", str(SR), "-ac", "1", "-i", "pipe:0", "-af", "highshelf=f=3000:g=2.5", "-f", "f32le", "pipe:1"], input=x.tobytes(), capture_output=True, check=True)
    return np.frombuffer(r.stdout, np.float32).copy()
NAMES = {}   # the name, said by Brian and re-rendered in Hamed's voice (OpenVoice tone converter): one voice
for _f in __import__("glob").glob(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../ov/names/dovy*.wav")):
    _x, _sr = sf.read(_f, dtype="float32")
    _r = subprocess.run(["ffmpeg", "-v", "error", "-f", "f32le", "-ar", str(_sr), "-ac", "1", "-i", "pipe:0", "-f", "f32le", "-ar", "48000", "pipe:1"], input=_x.tobytes(), capture_output=True, check=True)
    NAMES[os.path.basename(_f)[:-4]] = np.frombuffer(_r.stdout, np.float32).copy()
def rms(x): return float(np.sqrt(np.mean(x ** 2) + 1e-12))
async def tts(text, voice, words=False, pitch="+0Hz"):
    for attempt in range(6):
        try:
            buf = bytearray(); bounds = []
            async for ch in edge_tts.Communicate(text, voice, pitch=pitch, boundary="WordBoundary").stream():
                if ch["type"] == "audio": buf += ch["data"]
                elif ch["type"] == "WordBoundary":
                    bounds.append((ch["offset"] / 1e7, (ch["offset"] + ch["duration"]) / 1e7, ch["text"]))
            return decode(bytes(buf)), bounds
        except Exception:
            await asyncio.sleep(2 + attempt)
    raise RuntimeError(text)
async def line(k, text):
    text = prep(text).replace("differentiation", "differensheeayshun")
    ar, words = await tts(text, AR)
    spans = []
    for a, b, w in words:
        if ONLY.search(w):
            spans.append([a, b, w])
    level = rms(ar[np.abs(ar) > 0.02]) if np.any(np.abs(ar) > 0.02) else 0.1
    pieces = []; t = 0
    gap = np.zeros(int(PAUSE * SR), np.float32)
    for a, b, w in spans:
        key = "dovy_cc" if ".cc" in w.lower() else re.sub(r"[^a-z]+", "_", w.lower()).strip("_")
        if key not in NAMES: key = "dovy"
        en = NAMES[key].copy()
        en = trim(en); loud = en[np.abs(en) > 0.02]
        en *= level / (rms(loud) if len(loud) else 1)
        ia, ib = int(max(0, a - 0.01) * SR), int((b + 0.02) * SR)
        pieces += [ar[t:ia], gap, en, gap]; t = ib
    pieces.append(ar[t:])
    y = trim(np.concatenate(pieces))
    fade = int(0.005 * SR)
    sf.write(f"{out}/{int(k):02d}.wav", y, SR)
async def main():
    sem = asyncio.Semaphore(3)
    async def g(k, t):
        async with sem: await line(k, t)
    await asyncio.gather(*(g(k, t) for k, t in lines.items() if not only or k in only))
asyncio.run(main())
