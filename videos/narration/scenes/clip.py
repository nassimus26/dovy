"""clip.py frames_dir out.mp4 duration video_src gaps(json) voice:at [voice:at...]"""
import json, subprocess, sys
fdir, out, D, src, gaps = sys.argv[1], sys.argv[2], float(sys.argv[3]), sys.argv[4], json.loads(sys.argv[5])
voices = [(v.split(':')[0], float(v.split(':')[1])) for v in sys.argv[6:]]
XF = 0.3
segs = []; total = 0; i = 0
while total < D + 1:
    a, b = gaps[i % len(gaps)]; b = min(b, a + 1.3); segs.append((a, b)); total += (b - a) - XF; i += 1
inp = ["-framerate", "30", "-i", f"{fdir}/%05d.png", "-i", src]
for v, _ in voices: inp += ["-i", v]
f = [f"[1:a]asplit={len(segs)}" + "".join(f"[s{k}]" for k in range(len(segs)))]
for k, (a, b) in enumerate(segs):
    f.append(f"[s{k}]atrim=start={a}:end={b},asetpts=PTS-STARTPTS[g{k}]")
cur = "g0"
for k in range(1, len(segs)):
    f.append(f"[{cur}][g{k}]acrossfade=d={XF}[x{k}]"); cur = f"x{k}"
f.append(f"[{cur}]atrim=end={D},afade=t=in:d=0.05,afade=t=out:st={D-0.05}:d=0.05[bed]")
mix = ["[bed]"]
for j, (v, at) in enumerate(voices):
    f.append(f"[{j+2}:a]aresample=48000,aformat=channel_layouts=stereo,volume=10dB,alimiter=limit=0.89:attack=5:release=50,adelay={int(at*1000)}:all=1,apad,atrim=end={D}[v{j}]")
    mix.append(f"[v{j}]")
f.append("".join(mix) + f"amix=inputs={len(mix)}:duration=first:normalize=0[a]")
subprocess.run(["ffmpeg", "-v", "error", "-y", *inp, "-filter_complex", ";".join(f), "-map", "0:v", "-map", "[a]",
    "-t", str(D), "-c:v", "libx264", "-preset", "medium", "-crf", "20", "-tune", "stillimage", "-pix_fmt", "yuv420p",
    "-r", "30", "-c:a", "aac", "-b:a", "192k", "-ar", "48000", out], check=True)
print(out, len(segs), "music pieces")
