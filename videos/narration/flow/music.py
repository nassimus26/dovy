"""The music of the Dovy-Flow video, made here (no recording, no licence): music.py WORK OUT.wav. Pads, a soft plucked
figure, a bass and a light beat, whose parts come and go with the scenes, and small sounds where a picture asks for one."""
import json, sys
import numpy as np, soundfile as sf
from scipy.signal import butter, sosfilt, fftconvolve
work, out = sys.argv[1:3]; R = 48000; rng = np.random.default_rng(7)
T = json.loads(open(f"{work}/timing.js").read()[15:]); start, t = {}, 0
for s, v in T.items(): start[s] = t; t += v["frames"] / 30
N = int(t * R); L = np.zeros((N, 2), "f4"); beat = 60 / 92; bar = 4 * beat
hz = lambda m: 440 * 2 ** ((m - 69) / 12)
def put(bus, at, x, g=1.0, pan=0.0):
    i = int(at * R)
    if i >= N or i < 0: return
    x = x[:N - i]; bus[i:i + len(x), 0] += x * g * np.sqrt((1 - pan) / 2) * 1.41; bus[i:i + len(x), 1] += x * g * np.sqrt((1 + pan) / 2) * 1.41
def lp(x, f, o=2): return sosfilt(butter(o, f, fs=R, output="sos"), x)
def hp(x, f): return sosfilt(butter(2, f, "high", fs=R, output="sos"), x)
CH = [[50, 57, 60, 64, 65], [46, 53, 57, 62, 65], [41, 53, 57, 60, 64], [48, 55, 59, 62, 64]]      # Dm9, Bbmaj7, Fmaj7, Cmaj9
DARK = [[50, 57, 60, 65], [50, 58, 62, 65]]
pad, plk, bass, drm, fx = (np.zeros((N, 2), "f4") for _ in range(5))
where = lambda x: [s for s in start if start[s] <= x + 0.01][-1]
def padnote(m, d):
    n = int((d + 1.6) * R); tt = np.arange(n) / R; x = sum(np.sin(2 * np.pi * hz(m) * k * (1 + c) * tt + p) / k ** 1.7 for k in range(1, 6) for c, p in ((-.0018, 0), (.0021, 1.3)))
    return (x * np.minimum(1, tt / 0.9) * np.clip((d + 1.6 - tt) / 1.6, 0, 1)).astype("f4")
def pluck(m, d=0.9):
    tt = np.arange(int(d * R)) / R; return ((np.sin(2 * np.pi * hz(m) * tt) + 0.35 * np.sin(4 * np.pi * hz(m) * tt) * np.exp(-tt * 9) + 0.12 * np.sin(6 * np.pi * hz(m) * tt) * np.exp(-tt * 14)) * np.exp(-tt * 5.5) * np.minimum(1, tt / 0.004)).astype("f4")
kick = (lambda tt: np.sin(2 * np.pi * (46 * tt + 9 * (1 - np.exp(-tt * 28)))) * np.exp(-tt * 9))(np.arange(int(.4 * R)) / R).astype("f4")
hat = (hp(rng.standard_normal(int(.06 * R)), 7500) * np.exp(-np.arange(int(.06 * R)) / R * 75)).astype("f4")
clap = (hp(rng.standard_normal(int(.16 * R)), 1500) * np.exp(-np.arange(int(.16 * R)) / R * 30)).astype("f4")
b0 = start["meet"]; bars = []; x = 0.0
nb = max(1, round(b0 / bar)); b1 = b0 / nb                      # the opening's bars end exactly where "Meet Dovy-Flow" begins
for i in range(nb): bars.append((i * b1, b1, DARK[i % 2], "dark"))
x, i = b0, 0
while x < t: bars.append((x, bar, CH[i % 4], "main")); x += bar; i += 1
for at, d, ch, kind in bars:
    s = where(at); end = at > t - 5
    for j, m in enumerate(ch): put(pad, at, padnote(m, d), 0.055 if kind == "main" else 0.05, (j - 2) * 0.3)
    b = d / 4
    if kind == "dark":
        for q in range(8): put(plk, at + q * b / 2, pluck(ch[q % len(ch)] + 12, 0.5), 0.045, (-1) ** q * 0.4)
        continue
    quiet = False
    if not end:
        for q in range(8): put(plk, at + q * b / 2, pluck(ch[[1, 3, 4, 2, 3, 1, 4, 3][q]] + 12), (0.10 if q % 4 == 0 else 0.07), (-1) ** q * 0.45)
        for q in ((0, 1.4), (1.5, .9), (2.5, 1.2)): put(bass, at + q[0] * b, pluck(ch[0] - 12 + (12 if ch[0] < 44 else 0), q[1] * b + 0.4), 0.30)
        if not quiet and at > start["draw"] - 0.1:
            for q in range(4): put(drm, at + q * b, kick, 0.36)
            for q in range(8): put(drm, at + (q + 0.5) * b / 2, hat, 0.05, 0.3)
            for q in (1, 3): put(drm, at + q * b, clap, 0.055, -0.1)
def whoosh(d, up=True):
    n = int(d * R); x = rng.standard_normal(n); k = np.linspace(0, 1, n); lo, hi = lp(x, 700), lp(x, 3500); return ((lo * (1 - k) + hi * k if up else hi * (1 - k) + lo * k) * np.sin(np.pi * k) ** 2).astype("f4")
def chime(ms, g=1): return sum(np.pad(pluck(m, 1.6), (int(i * .07 * R), int((len(ms) - i) * .07 * R))) for i, m in enumerate(ms)) * g
for s in list(start)[1:]: put(fx, start[s] - 0.42, whoosh(0.8), 0.13)
def thud(): tt = np.arange(int(.9 * R)) / R; return ((np.sin(2 * np.pi * (38 * tt + 6 * (1 - np.exp(-tt * 20)))) + 0.25 * lp(rng.standard_normal(len(tt)), 500)) * np.exp(-tt * 6)).astype("f4")
A = lambda s, n, i=0: start[s] + T[s]["at"][n][i]; span = lambda s, n, f: A(s, n) + (A(s, n, 1) - A(s, n)) * f
YES = [74, 81]; GOOD = [77, 81, 84, 89]
put(fx, start["meet"], thud(), 0.40); put(fx, start["meet"] + .1, chime([74, 77, 81, 86]), 0.10)
for s, n, f, k, g in (("want", "work", .6, GOOD, .08), ("draw", "drag", .5, 0, .12), ("draw", "set", .3, YES, .05), ("draw", "pull", .6, YES, .08), ("kinds", "many", .1, YES, .04), ("kinds", "dovy", .1, YES, .06),
    ("try", "when", .85, GOOD, .08), ("try", "pub", .35, GOOD, .11), ("script", "shop", .7, YES, .08), ("script", "bad", .5, 0, .22), ("both", "code", .6, YES, .07),
    ("back", "ver", .8, YES, .07), ("air", "here", .7, GOOD, .1), ("ask", "ask", .42, YES, .06), ("ask", "wait", .8, GOOD, .09), ("start", "once", .3, YES, .07),
    ("many", "die", .1, 0, .42), ("many", "die", .86, YES, .08), ("node", "node", .27, 0, .36), ("pay", "pay", .75, GOOD, .1), ("code", "write", .85, 0, .2), ("home", "big", .84, GOOD, .08), ("eco", "ai", .8, GOOD, .08)):
    put(fx, span(s, n, f), chime(k) if k else thud(), g)
put(fx, start["close"] + .1, thud(), 0.38); put(fx, start["close"] + .2, chime([74, 77, 81, 86]), 0.10)
pad = np.stack([lp(pad[:, c], 1500) for c in (0, 1)], 1); drm = np.stack([lp(drm[:, c], 9000) for c in (0, 1)], 1)
ir = rng.standard_normal((int(1.9 * R), 2)) * np.exp(-np.arange(int(1.9 * R)) / R * 3.4)[:, None]; ir /= np.sqrt((ir ** 2).sum(0))
wet = np.stack([lp(hp(fftconvolve((pad * .5 + plk + fx * .7)[:, c], ir[:, c])[:N], 200), 5000) for c in (0, 1)], 1)
mix = pad + plk + bass + drm + fx + 0.42 * wet
mix *= (np.minimum(1, np.arange(N) / R / 0.8) * np.clip((t - np.arange(N) / R) / 2.2, 0, 1))[:, None]
mix /= np.abs(mix).max() / 0.8; sf.write(out, mix.astype("f4"), R); print("music", round(t, 2), "rms dB", round(float(20 * np.log10(np.sqrt((mix ** 2).mean()))), 1))
