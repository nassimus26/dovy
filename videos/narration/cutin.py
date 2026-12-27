"""cutin.py IN OUT AT[-END] CLIP [CLIP...]: cuts the clips into IN at AT seconds (a scene boundary), one after another,
replacing IN from AT to END when END is given,
with one re-encode (libx264 crf 20, stillimage), as the monitoring scene was cut in."""
import subprocess, sys
src, out, span, clips = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4:]
at, end = (float(x) for x in span.split("-")) if "-" in span else (float(span), float(span))
FPS = 30
fa = round(at * FPS)
fe = round(end * FPS)
inp = ["-i", src]
for c in clips: inp += ["-i", c]
f = ["[0:v]split=2[va][vb]", "[0:a]asplit=2[aa][ab]",
     f"[va]trim=end_frame={fa},setpts=PTS-STARTPTS[v0]", f"[aa]atrim=end={fa / FPS},asetpts=PTS-STARTPTS[a0]",
     f"[vb]trim=start_frame={fe},setpts=PTS-STARTPTS[vz]", f"[ab]atrim=start={fe / FPS},asetpts=PTS-STARTPTS[az]"]
# A cut at the very start has no head: the clips come first (the opening slides of 27 December 2026).
head = fa > 0
if not head:
    f[0] = "[0:v]null[vb]"; f[1] = "[0:a]anull[ab]"; del f[2:4]
parts = "[v0][a0]" if head else ""
for k in range(len(clips)):
    f.append(f"[{k+1}:v]fps={FPS},setpts=PTS-STARTPTS[c{k}v]")
    f.append(f"[{k+1}:a]aresample=48000,aformat=channel_layouts=stereo,asetpts=PTS-STARTPTS[c{k}a]")
    parts += f"[c{k}v][c{k}a]"
parts += "[vz][az]"
f.append(parts + f"concat=n={len(clips) + (2 if head else 1)}:v=1:a=1[v][a]")
subprocess.run(["ffmpeg", "-v", "error", "-y", *inp, "-filter_complex", ";".join(f), "-map", "[v]", "-map", "[a]",
    "-c:v", "libx264", "-preset", "medium", "-crf", "20", "-tune", "stillimage", "-pix_fmt", "yuv420p", "-r", str(FPS),
    "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-movflags", "+faststart", out], check=True)
print(out)
