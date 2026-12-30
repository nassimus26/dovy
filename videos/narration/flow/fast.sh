# fast.sh CRF: the whole video 1.6% faster (nas, 29 and 30 December 2026: 0.8% twice): the same frames at 30.48 a second, the voice at the same pitch
ffmpeg -v error -y -r 30.48 -f concat -safe 0 -i list.txt -i mix.wav -map 0:v -map 1:a -r 30.48 -af atempo=1.016 -vf scale=out_range=tv:out_color_matrix=bt709,format=yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 -c:v libx264 -preset slow -crf $1 -aq-mode 3 -c:a aac -b:a 80k -movflags +faststart -shortest fast$1.mp4
python3 - <<'P'
import re
s = open("Dovy-Flow-normal.srt").read()
def f(m):
    h, mi, se, ms = map(int, m.groups()); x = round((((h * 60 + mi) * 60 + se) * 1000 + ms) / 1.016)
    return "%02d:%02d:%02d,%03d" % (x // 3600000, x // 60000 % 60, x // 1000 % 60, x % 1000)
open("Dovy-Flow.srt", "w").write(re.sub(r"(\d\d):(\d\d):(\d\d),(\d\d\d)", f, s))
P
echo ok > fast$1.done
