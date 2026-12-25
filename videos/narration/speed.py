"""speed.py IN.srt OUT.srt FACTOR: the subtitles of a video played FACTOR times faster (every time divided by it)."""
import re, sys
src, out, k = sys.argv[1], sys.argv[2], float(sys.argv[3])
vtt = src.endswith('.vtt')
def ts(s):
    h, m, r = s.split(':', 2); return int(h) * 3600 + int(m) * 60 + float(r.replace(',', '.'))
def fmt(t):
    ms = round(t * 1000); h, ms = divmod(ms, 3600000); m, ms = divmod(ms, 60000); s, ms = divmod(ms, 1000)
    return f"{h:02}:{m:02}:{s:02}{'.' if vtt else ','}{ms:03}"
text = re.sub(r'(\d+:\d+:\d+[.,]\d+) --> (\d+:\d+:\d+[.,]\d+)',
              lambda m: f"{fmt(ts(m[1]) / k)} --> {fmt(ts(m[2]) / k)}", open(src).read())
open(out, 'w').write(text); print(out)
