"""mix.py WORK MUSIC OUT.wav: the voice of every scene at its place, the music under it, lower while the voice speaks."""
import json, subprocess, sys
import numpy as np, soundfile as sf
from scipy.signal import butter, sosfiltfilt
work, music, out = sys.argv[1:4]; R = 48000
T = json.loads(open(f"{work}/timing.js").read()[15:]); m, _ = sf.read(music, dtype="float32"); N = len(m); v = np.zeros(N, "f4"); t = 0
for s, x in T.items():
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", f"{work}/{s}.wav", "-ac", "1", "-ar", str(R), "-f", "f32le", "-"], capture_output=True, check=True).stdout
    a = np.frombuffer(raw, "<f4"); i = int((t + x["voice"]) * R); v[i:i + len(a)] += a[:N - i]; t += x["frames"] / 30
db = lambda x: 20 * np.log10(np.sqrt((x ** 2).mean()) + 1e-9)
said = np.abs(v) > 0.02; act = sosfiltfilt(butter(1, 1.6, fs=R, output="sos"), (np.convolve(np.abs(v), np.ones(4800) / 4800, "same") > 0.006).astype("f4")); act = np.clip(act, 0, 1)
v *= 10 ** ((-17 - db(v[np.convolve(np.abs(v), np.ones(4800) / 4800, "same") > 0.006])) / 20)
m *= 10 ** ((-25.5 - db(m)) / 20); m *= (10 ** (-7.5 * act / 20))[:, None]
x = v[:, None] + m; pk = np.abs(x).max()
sf.write(out, x, R, subtype="FLOAT"); print("voice", round(db(v[act > .8]), 1), "music under it", round(db(m[act > .8]), 1), "music alone", round(db(m[act < .1]), 1), "peak", round(float(pk), 2))
