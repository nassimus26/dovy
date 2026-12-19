"""build_ar.py video.mp4 english.srt voices_dir music.wav vocals.wav out.mp4 out.srt lines.json

Makes the Arabic version of a narrated video. Cue i of the English subtitles is where line i
was spoken; its Arabic line (voices_dir/NN.wav) starts at the same moment. When the Arabic
line is longer than the room before the next line, the picture holds the frame at the end of
the English line for the missing time, and the music (the video's own, separated from the
voice) is lengthened there by repeating the seconds just before, cross-faded."""
import json, re, subprocess, sys, textwrap
import numpy as np, soundfile as sf

video, srt, vdir, music_f, vocals_f, out, out_srt, lines_f = sys.argv[1:9]
FPS, SR = 30, 48000
GAP = 0.35          # silence kept before the next line
VGAIN = 10 ** (0.7 / 20)   # measured, to match the English narration (about -15 dB while speaking)
XF = 0.25           # cross-fade of the music joins

def ts(s):
    h, m, r = s.strip().split(':', 2); return int(h) * 3600 + int(m) * 60 + float(r.replace(',', '.'))
cues = []
for b in open(srt).read().split('\n\n'):
    if '-->' not in b: continue
    L = b.strip().split('\n'); i = [k for k, l in enumerate(L) if '-->' in l][0]
    a, z = L[i].split('-->'); cues.append((int(L[0]), ts(a), ts(z)))
dur = float(subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", video], capture_output=True, text=True).stdout)
texts = json.load(open(lines_f))

def load(f):
    x, sr = sf.read(f, always_2d=True, dtype='float32')
    if sr != SR:
        r = subprocess.run(["ffmpeg", "-v", "error", "-i", f, "-f", "f32le", "-ac", str(x.shape[1]), "-ar", str(SR), "pipe:1"], capture_output=True, check=True)
        x = np.frombuffer(r.stdout, np.float32).reshape(-1, x.shape[1]).copy()
    return x
music = load(music_f)
if music.shape[1] == 1: music = np.repeat(music, 2, 1)
vocals = load(vocals_f).mean(1)

def active_rms(x):
    a = x[np.abs(x) > 0.03]; return float(np.sqrt(np.mean(a ** 2))) if len(a) else 0.1
target = active_rms(vocals)                       # loudness of the English narration while speaking

holds = []                                        # (frame index held, extra frames, original time)
voices = []
for k, (n, s, e) in enumerate(cues):
    v = load(f"{vdir}/{n:02d}.wav").mean(1)
    v *= target / active_rms(v) * VGAIN
    nxt = cues[k + 1][1] if k + 1 < len(cues) else dur
    room = nxt - s - GAP
    extra = max(0.0, len(v) / SR - room)
    if extra > 0:
        h = min(max(e + 0.05, s + 0.5), nxt - 0.05)   # just after the English line ended
        hf = int(round(h * FPS))
        holds.append((hf, int(np.ceil(extra * FPS)), hf / FPS))
    voices.append((n, s, v))

def new_time(t):
    return t + sum(x / FPS for hf, x, ht in holds if ht <= t)

# music, lengthened at each hold: after sample i the seconds just before i play again. The repeat
# ends exactly where the original resumes, so only its start needs a cross-fade over what came before.
res = np.zeros((0, 2), np.float32); prev = 0; f = int(XF * SR)
for hf, x, ht in holds:
    i = int(round(ht * SR)); add = int(round(x / FPS * SR))
    res = np.concatenate([res, music[prev:i]])
    rep = music[max(0, i - add - f): i].copy()
    k = min(f, len(rep), len(res))
    w = np.linspace(0, 1, k, dtype=np.float32)[:, None]
    res[len(res) - k:] = res[len(res) - k:] * (1 - w) + rep[:k] * w
    res = np.concatenate([res, rep[k:]]); prev = i
res = np.concatenate([res, music[prev:]])
total = int(round(new_time(dur) * SR))
mix = np.zeros((max(total, len(res)), 2), np.float32); mix[:len(res)] += res
for n, s, v in voices:
    i = int(round(new_time(s) * SR)); mix[i:i + len(v)] += v[:, None]
sf.write(out + ".wav", mix[:total], SR)

# video: segments of the original with held frames between them
f = []; parts = []; prevf = 0; n = len(holds)
f.append(f"[0:v]split={2 * n + 1}" + "".join(f"[s{i}]" for i in range(2 * n + 1)))
for i, (hf, x, ht) in enumerate(holds):
    f.append(f"[s{2*i}]trim=start_frame={prevf}:end_frame={hf},setpts=PTS-STARTPTS[p{i}]")
    f.append(f"[s{2*i+1}]trim=start_frame={hf-1}:end_frame={hf},setpts=PTS-STARTPTS,loop=loop={x-1}:size=1:start=0,setpts=N/{FPS}/TB[h{i}]")
    parts += [f"[p{i}]", f"[h{i}]"]; prevf = hf
f.append(f"[s{2*n}]trim=start_frame={prevf},setpts=PTS-STARTPTS[pe]"); parts.append("[pe]")
f.append("".join(parts) + f"concat=n={len(parts)}:v=1:a=0[v]")
f.append("[1:a]alimiter=limit=0.95:attack=5:release=50[a]")
subprocess.run(["ffmpeg", "-v", "error", "-y", "-threads", "4", "-i", video, "-i", out + ".wav", "-filter_complex", ";".join(f),
                "-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-preset", "medium", "-crf", "22", "-tune", "stillimage",
                "-pix_fmt", "yuv420p", "-threads", "4", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", "-shortest", out], check=True)

# Arabic subtitles
def fmt(t):
    ms = round(t * 1000); h, ms = divmod(ms, 3600000); m, ms = divmod(ms, 60000); s, ms = divmod(ms, 1000)
    return f"{h:02}:{m:02}:{s:02},{ms:03}"
rows = []
for k, (n, s, v) in enumerate(voices):
    a = new_time(s); z = a + len(v) / SR
    txt = "\n".join(textwrap.wrap(texts[str(n)], 48))
    rows.append(f"{k + 1}\n{fmt(a)} --> {fmt(z)}\n{txt}")
open(out_srt, "w").write("\n\n".join(rows) + "\n")
print(f"{len(holds)} holds, {sum(x for _, x, _ in holds) / FPS:.1f} s added, {new_time(dur):.1f} s in all")
