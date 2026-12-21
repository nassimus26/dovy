"""replacecue.py FILE A B NEWLEN 'start|end|text' : drops the cues inside [A, B), shifts later cues by NEWLEN - (B - A)
and adds the given cue (times in the new video, \\n for line breaks)."""
import sys, re
path, a, b, newlen, cue = sys.argv[1], float(sys.argv[2]), float(sys.argv[3]), float(sys.argv[4]), sys.argv[5]
vtt = path.endswith('.vtt'); shift = newlen - (b - a)
def ts(s):
    h, m, r = s.split(':', 2); return int(h) * 3600 + int(m) * 60 + float(r.replace(',', '.'))
def fmt(t):
    ms = round(t * 1000); h, ms = divmod(ms, 3600000); m, ms = divmod(ms, 60000); s, ms = divmod(ms, 1000)
    return f"{h:02}:{m:02}:{s:02}{'.' if vtt else ','}{ms:03}"
cues = []
for blk in open(path).read().split('\n\n'):
    if '-->' not in blk: continue
    lines = blk.strip().split('\n'); i = [k for k, l in enumerate(lines) if '-->' in l][0]
    s, e = [ts(x.strip()) for x in lines[i].split('-->')]
    if a - 1e-6 <= s < b: continue
    if s >= b: s, e = s + shift, e + shift
    cues.append((s, e, '\n'.join(lines[i + 1:])))
s, e, text = cue.split('|', 2); cues.append((float(s), float(e), text.replace('\\n', '\n'))); cues.sort()
out = [('' if vtt else f"{n}\n") + f"{fmt(s)} --> {fmt(e)}\n{t}" for n, (s, e, t) in enumerate(cues, 1)]
open(path, 'w').write(('WEBVTT\n\n' if vtt else '') + '\n\n'.join(out) + '\n'); print(path, len(cues))
