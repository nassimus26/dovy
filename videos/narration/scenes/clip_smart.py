"""clip_smart.py FRAMES_DIR OUT.mov VIDEO GAPS(json) [VOICE.wav AT]: what clip.py makes (the frames, the video's own music
from its music-only stretches chained with 0.3 s cross-fades, the voice at +10 dB, limited), with the music chained in
numpy: ffmpeg 6.1 on Linux writes no sound at all with clip.py's filter graph. The sound stays PCM until the cut.
A gap written [a, b, 1] is taken whole: the video's own sentence, for a scene that is only held longer (no VOICE)."""
import json, os, subprocess, sys
import numpy as np
fdir, out, src, gaps, voice, at = sys.argv[1], sys.argv[2], sys.argv[3], json.loads(sys.argv[4]), *(sys.argv[5:7] or (None, 0))
R, XF = 48000, int(0.3 * 48000)
def pcm(args, *af):
    raw = subprocess.run(["ffmpeg", "-v", "error", *args, *af, "-ac", "2", "-ar", str(R), "-f", "f32le", "-"], check=True, capture_output=True).stdout
    return np.frombuffer(raw, "<f4").reshape(-1, 2)
n = len(os.listdir(fdir)); N = n * R // 30
pieces = [pcm(["-ss", str(a), "-t", str(b - a if whole else min(b - a, 1.3)), "-i", src, "-vn"]) for a, b, *whole in gaps]
bed = pieces[0].copy(); i = 1
up = np.sqrt(np.linspace(0, 1, XF, dtype="f4"))[:, None]         # equal power
while len(bed) < N:
    p = pieces[i % len(pieces)]; i += 1
    bed = np.concatenate([bed[:-XF], bed[-XF:] * up[::-1] + p[:XF] * up, p[XF:]])
mix = bed[:N].copy(); edge = int(0.05 * R); f = np.linspace(0, 1, edge, dtype="f4")[:, None]
mix[:edge] *= f; mix[-edge:] *= f[::-1]
v = voice and pcm(["-i", voice], "-af", "aresample=48000,aformat=channel_layouts=stereo,volume=10dB,alimiter=limit=0.89:attack=5:release=50")
if voice:
    s = int(float(at) * R); assert s + len(v) <= N, "the voice is longer than the scene"
    mix[s:s + len(v)] += v
subprocess.run(["ffmpeg", "-v", "error", "-y", "-framerate", "30", "-i", f"{fdir}/%05d.png", "-f", "f32le", "-ar", str(R), "-ac", "2", "-i", "-",
    "-c:v", "libx264", "-preset", "medium", "-crf", "14", "-tune", "stillimage", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le", out],
    input=np.clip(mix, -1, 1).astype("<f4").tobytes(), check=True)
print(out, n, "frames,", i, "music pieces, peak", round(float(np.abs(mix).max()), 2))
