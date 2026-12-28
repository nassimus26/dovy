"""cutmulti.py IN OUT A[-B]=CLIP [A[-B]=CLIP ...]: cuts each clip into IN at A seconds (a scene boundary), replacing IN
from A to B when B is given, all in one re-encode (libx264 crf 20, stillimage) so that several changes of a day cost
one generation. The spans are times of IN, in any order, and must not overlap."""
import subprocess, sys
src, out = sys.argv[1], sys.argv[2]
FPS = 30
spans = []
for spec in sys.argv[3:]:
    span, clip = spec.split("=", 1)
    a, b = (float(x) for x in span.split("-")) if "-" in span else (float(span), float(span))
    spans.append((round(a * FPS), round(b * FPS), clip))
spans.sort()
total = int(subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v", "-show_entries", "stream=nb_frames", "-of", "csv=p=0", src],
    capture_output=True, text=True, check=True).stdout)
tail = spans[-1][1] < total                      # a clip that replaces the end of IN leaves nothing after it
n = len(spans)
m = n + tail
inp = ["-i", src]
for _, _, c in spans: inp += ["-i", c]
f = [f"[0:v]split={m}" + "".join(f"[sv{k}]" for k in range(m)), f"[0:a]asplit={m}" + "".join(f"[sa{k}]" for k in range(m))]
parts = ""; start = 0
for k, (fa, fe, _) in enumerate(spans):
    assert fa >= start, "the spans overlap"
    f.append(f"[sv{k}]trim=start_frame={start}:end_frame={fa},setpts=PTS-STARTPTS[v{k}]")
    f.append(f"[sa{k}]atrim=start={start / FPS}:end={fa / FPS},asetpts=PTS-STARTPTS[a{k}]")
    f.append(f"[{k + 1}:v]fps={FPS},setpts=PTS-STARTPTS[c{k}v]")
    f.append(f"[{k + 1}:a]aresample=48000,aformat=channel_layouts=stereo,asetpts=PTS-STARTPTS[c{k}a]")
    parts += f"[v{k}][a{k}][c{k}v][c{k}a]"; start = fe
if tail:
  f.append(f"[sv{n}]trim=start_frame={start},setpts=PTS-STARTPTS[v{n}]")
  f.append(f"[sa{n}]atrim=start={start / FPS},asetpts=PTS-STARTPTS[a{n}]")
  parts += f"[v{n}][a{n}]"
f.append(parts + f"concat=n={2 * n + tail}:v=1:a=1[v][a]")
subprocess.run(["ffmpeg", "-v", "error", "-y", *inp, "-filter_complex", ";".join(f), "-map", "[v]", "-map", "[a]",
    "-c:v", "libx264", "-preset", "medium", "-crf", "20", "-tune", "stillimage", "-pix_fmt", "yuv420p", "-r", str(FPS),
    "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-movflags", "+faststart", out], check=True)
print(out)
