"""shorten.py IN.mp4 IN.srt OUT.mp4 OUT.srt SECONDS KEEP [from-to ...]

A shorter video: leaves out the stretches given (seconds, best on scene changes), shortens every pause of the voice
to KEEP seconds, then plays the whole a little faster to last SECONDS. In a shortened pause the sound loses its middle,
cut where the music fits best; the picture plays faster instead, so nothing jumps."""
import re, subprocess, sys
import numpy as np
from numpy.lib.stride_tricks import sliding_window_view

SRC, SRT, OUT, OUTSRT = sys.argv[1:5]
TARGET, KEEP = float(sys.argv[5]), float(sys.argv[6])
SKIPS = [tuple(map(float, a.split('-'))) for a in sys.argv[7:]]
R, FPS, W, H, FADE = 48000, 30, 1920, 1080, 0.06

pcm = subprocess.run(['ffmpeg', '-v', 'error', '-i', SRC, '-vn', '-ac', '2', '-ar', str(R), '-f', 'f32le', '-'],
                     capture_output=True, check=True).stdout
a = np.frombuffer(pcm, 'f4').reshape(-1, 2)
mono = a.mean(1)
end = len(a) / R

# Pauses: 20 ms steps close to the level of the music around them.
n = len(mono) // 960
lv = 20 * np.log10(np.sqrt((mono[:n * 960].reshape(n, 960) ** 2).mean(1)) + 1e-9)
floor = np.percentile(sliding_window_view(np.pad(lv, 250, mode='edge'), 501), 6, axis=1)
quiet = np.append(lv < floor + 4.5, False)
pauses, s = [], None
for i, v in enumerate(quiet):
    if v and s is None: s = i
    if not v and s is not None:
        if i - s >= 10: pauses.append((s / 50, i / 50))
        s = None

# Cuts of the sound (c0, c1), and the pause (p0, p1) over which the picture catches up (none for a skip).
cuts = [(x, y, None) for x, y in SKIPS]
for p0, p1 in pauses:
    if p1 - p0 < KEEP + .1 or p1 > end - 4 or any(p0 < y + .3 and p1 > x - .3 for x, y in SKIPS): continue
    c0, want = p0 + KEEP * .45, p1 - p0 - KEEP
    i, w = int(c0 * R), int(FADE * R)
    ref = mono[i:i + w:8]
    best = max(range(-int(.05 * R), int(.05 * R), 24), key=lambda d: float(
        np.dot(ref, mono[i + int(want * R) + d:][:w:8])
        / (np.linalg.norm(mono[i + int(want * R) + d:][:w:8]) + 1e-9)))
    cuts.append((c0, c0 + want + best / R, (p0, p1)))
cuts.sort()
out, at = [], 0
w = int(FADE * R)
up = np.sqrt(np.linspace(0, 1, w, dtype='f4'))[:, None]
head = None
points = [(0., 0.)]                       # (time after the cuts, time in the source)
gone = 0.
for c0, c1, p in cuts:
    i, j = int(c0 * R), int(c1 * R)
    seg = a[at:i + w].copy()
    if head is not None: seg[:w] = seg[:w] * up + head * up[::-1]
    head = seg[-w:].copy(); out.append(seg[:-w]); at = j
    if p: points += [(p[0] - gone, p[0]), (p[1] - gone - (c1 - c0), p[1])]
    else: points += [(c0 - gone - 1e-6, c0 - 1e-6), (c0 - gone, c1)]
    gone += c1 - c0
seg = a[at:].copy(); seg[:w] = seg[:w] * up + head * up[::-1]; out.append(seg)
points.append((end - gone, end))
sound = np.concatenate(out)
k = len(sound) / R / TARGET
print(f'{len(cuts)} cuts take {gone:.1f} s, {len(sound) / R:.1f} s left, played {k:.4f} times faster')
if OUT == '-': sys.exit()
X, Y = map(np.array, zip(*points))

def ts(t):
    h, m, r = t.split(':'); return int(h) * 3600 + int(m) * 60 + float(r.replace(',', '.'))
def fmt(t):
    ms = round(t * 1000); return f'{ms // 3600000:02}:{ms // 60000 % 60:02}:{ms // 1000 % 60:02},{ms % 1000:03}'
cues = []
for c in open(SRT).read().strip().split('\n\n'):
    _, t, *text = c.split('\n')
    t0, t1 = map(ts, t.split(' --> '))
    if any(x - .3 <= t0 < y - .3 for x, y in SKIPS): continue
    t0, t1 = (float(np.interp(t, Y, X)) / k for t in (t0, t1))
    cues.append(f'{len(cues) + 1}\n{fmt(t0)} --> {fmt(t1)}\n' + '\n'.join(text))
open(OUTSRT, 'w').write('\n\n'.join(cues) + '\n')

sound.tofile(OUT + '.f32')
frames = int(TARGET * FPS)
want = np.minimum(np.interp(np.arange(frames) / FPS * k + 1e-4, X, Y) * FPS, end * FPS - 1).astype(int)
dec = subprocess.Popen(['ffmpeg', '-v', 'error', '-i', SRC, '-an', '-pix_fmt', 'yuv420p', '-f', 'rawvideo', '-'],
                       stdout=subprocess.PIPE, bufsize=1 << 22)
enc = subprocess.Popen(['ffmpeg', '-v', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'yuv420p', '-s', f'{W}x{H}',
                        '-r', str(FPS), '-i', '-', '-f', 'f32le', '-ar', str(R), '-ac', '2', '-i', OUT + '.f32',
                        '-af', f'atempo={k:.6f}', '-c:v', 'libx264', '-preset', 'veryfast', '-crf', '18',
                        '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-b:a', '192k', '-t', str(TARGET), OUT],
                       stdin=subprocess.PIPE)
have, buf = -1, None
for f in want:
    while have < f:
        b = dec.stdout.read(W * H * 3 // 2)
        if len(b) < W * H * 3 // 2: break
        buf = b; have += 1
    enc.stdin.write(buf)
enc.stdin.close(); dec.kill()
subprocess.run(['rm', OUT + '.f32'])
sys.exit(enc.wait())
