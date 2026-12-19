"""Inserts narration lines into a video: at each point the picture holds the
frame there, and the line plays over a looped stretch of the video's own music.
Usage: python3 splice.py IN OUT  t:wav:bedStart  [t:wav:bedStart ...]
"""
import subprocess
import sys
import wave

FPS = 30
PRE, POST = 0.30, 0.30
GAIN_DB = 10.0
XF = 0.30


def wav_len(path):
    with wave.open(path) as w:
        return w.getnframes() / w.getframerate()


src, out = sys.argv[1], sys.argv[2]
points = []
for arg in sys.argv[3:]:
    t, wav, bed, hold_at = arg.split(":")
    t = round(float(t) * FPS) / FPS
    h = round(float(hold_at) * FPS)
    d = PRE + wav_len(wav) + POST
    d = round(d * FPS) / FPS
    points.append((t, wav, float(bed), d, h))
points.sort()

inputs = ["-i", src]
for _, wav, _, _, _ in points:
    inputs += ["-i", wav]

f = []
n = len(points)
# Video: original parts, each followed by a held frame.
f.append(f"[0:v]split={2 * n + 1}" + "".join(f"[vs{i}]" for i in range(2 * n + 1)))
f.append(f"[0:a]asplit={2 * n + 1}" + "".join(f"[as{i}]" for i in range(2 * n + 1)))
prev = 0.0
vparts, aparts = [], []
for i, (t, wav, bed, d, h) in enumerate(points):
    s0, s1 = round(prev * FPS), round(t * FPS)
    f.append(f"[vs{2*i}]trim=start_frame={s0}:end_frame={s1},setpts=PTS-STARTPTS[v{i}a]")
    hold = round(d * FPS)
    f.append(f"[vs{2*i+1}]trim=start_frame={h}:end_frame={h + 1},setpts=PTS-STARTPTS,loop=loop={hold - 1}:size=1:start=0,setpts=N/{FPS}/TB[v{i}h]")
    # Audio: the original up to t, fading out briefly.
    f.append(f"[as{2*i}]atrim=start={prev}:end={t},asetpts=PTS-STARTPTS,afade=t=out:st={t - prev - 0.03}:d=0.03[a{i}a]")
    # The bed: a 1.2 s music stretch, cross-faded with itself until it lasts d.
    reps = int(d / (1.2 - XF)) + 2
    f.append(f"[as{2*i+1}]atrim=start={bed}:end={bed + 1.2},asetpts=PTS-STARTPTS,asplit={reps}" + "".join(f"[b{i}_{k}]" for k in range(reps)))
    cur = f"b{i}_0"
    for k in range(1, reps):
        nxt = f"b{i}_x{k}"
        f.append(f"[{cur}][b{i}_{k}]acrossfade=d={XF}[{nxt}]")
        cur = nxt
    f.append(f"[{cur}]atrim=end={d},afade=t=in:d=0.03,afade=t=out:st={d - 0.03}:d=0.03[bed{i}]")
    # The voice, at 48 kHz stereo, louder, after a short pause.
    f.append(f"[{i + 1}:a]aresample=48000,aformat=channel_layouts=stereo,volume={GAIN_DB}dB,alimiter=limit=0.89:attack=5:release=50,adelay={int(PRE * 1000)}:all=1,apad,atrim=end={d}[vo{i}]")
    f.append(f"[bed{i}][vo{i}]amix=inputs=2:duration=first:normalize=0[a{i}h]")
    vparts += [f"[v{i}a]", f"[v{i}h]"]
    aparts += [f"[a{i}a]", f"[a{i}h]"]
    prev = t
f.append(f"[vs{2*n}]trim=start_frame={round(prev * FPS)},setpts=PTS-STARTPTS[vend]")
f.append(f"[as{2*n}]atrim=start={prev},asetpts=PTS-STARTPTS,afade=t=in:d=0.03[aend]")
vparts.append("[vend]")
aparts.append("[aend]")
f.append("".join(v + a for v, a in zip(vparts, aparts)) + f"concat=n={len(vparts)}:v=1:a=1[v][a]")

cmd = ["ffmpeg", "-v", "error", "-y", "-threads", "4", *inputs, "-filter_complex", ";".join(f),
       "-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-preset", "medium", "-crf", "22", "-tune", "stillimage",
       "-pix_fmt", "yuv420p", "-threads", "4", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", out]
subprocess.run(cmd, check=True)
for t, wav, _, d, _ in points:
    print(f"inserted {wav} at {t:.3f} for {d:.3f}s (voice from {t + PRE:.3f})")
