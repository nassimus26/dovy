"""tidy.py IN OUT SRT_IN SRT_OUT CLEAN FULL FROM SHOW END CUT_A CUT_B: two repairs of a desktop video, in one re-encode.

The "Tests can read, set and mock" panel of the private-by-default scene shows once, with the voice: frames FROM..SHOW
get the panel's place from the clean frame CLEAN, then it fades in over 10 frames, and stays as in frame FULL up to END.
Frames CUT_A..CUT_B, a scene said twice, are cut out, the music cross-faded over 0.15 s, and the subtitles moved."""
import os, re, subprocess, sys

src, out, sin, sout = sys.argv[1:5]
clean, full, start, show, end, a, b = (int(x) for x in sys.argv[5:12])
FPS, XF = 30, 0.15
BOX = "720:160:90:680"
f = [
    "[0:v]split=4[m][c][f][z]",
    f"[c]trim=start_frame={clean}:end_frame={clean + 1},crop={BOX},setpts=PTS-STARTPTS,loop=loop=-1:size=1:start=0,setpts=N/{FPS}/TB[cl]",
    f"[f]trim=start_frame={full}:end_frame={full + 1},crop={BOX},setpts=PTS-STARTPTS,loop=loop=-1:size=1:start=0,setpts=N/{FPS}/TB,"
    f"format=yuva420p,fade=t=in:s={show}:n=10:alpha=1[fu]",
    f"[m]trim=end_frame={a},setpts=PTS-STARTPTS[head]",
    f"[head][cl]overlay=90:680:shortest=1:enable='between(n,{start},{show + 10})'[h1]",
    f"[h1][fu]overlay=90:680:shortest=1:enable='between(n,{show},{end - 1})'[h2]",
    f"[z]trim=start_frame={b},setpts=PTS-STARTPTS[tail]",
    "[h2]format=yuv420p[h3]",
    "[h3][tail]concat=n=2:v=1:a=0[v]",
    "[0:a]asplit=2[aa][ab]",
    f"[aa]atrim=end={a / FPS + XF},asetpts=PTS-STARTPTS[a0]",
    f"[ab]atrim=start={b / FPS},asetpts=PTS-STARTPTS[a1]",
    f"[a0][a1]acrossfade=d={XF}[a]",
]
subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", src, "-filter_complex", ";".join(f), "-map", "[v]", "-map", "[a]",
    "-c:v", "libx264", "-preset", "medium", "-crf", os.environ.get("CRF", "20"), "-tune", "stillimage", "-pix_fmt", "yuv420p", "-r", str(FPS),
    "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-movflags", "+faststart", out], check=True)


def secs(t):
    h, m, s = t.replace(",", ".").split(":")
    return int(h) * 3600 + int(m) * 60 + float(s)


def text(t):
    ms = round(t * 1000)
    return f"{ms // 3600000:02}:{ms // 60000 % 60:02}:{ms // 1000 % 60:02},{ms % 1000:03}"


cues = []
for block in re.split(r"\n\s*\n", open(sin, encoding="utf-8").read().strip()):
    lines = block.split("\n")
    s, e = (secs(x) for x in lines[1].split(" --> "))
    if a / FPS <= s < b / FPS:
        print("removed:", " ".join(lines[2:]))
        continue
    d = (b - a) / FPS if s >= b / FPS else 0
    cues.append(f"{len(cues) + 1}\n{text(s - d)} --> {text(e - d)}\n" + "\n".join(lines[2:]))
open(sout, "w", encoding="utf-8").write("\n\n".join(cues) + "\n")
print(out)
