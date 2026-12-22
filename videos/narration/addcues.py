"""addcues.py FILE AT SHIFT 'start|end|text' ... : shifts every cue at or after AT by SHIFT
seconds and adds the given cues (times in the new video, text with \\n for line breaks)."""
import re, sys
path, at, shift = sys.argv[1], float(sys.argv[2]), float(sys.argv[3])
vtt = path.endswith('.vtt')
def ts(s):
    h, m, r = s.split(':', 2); return int(h) * 3600 + int(m) * 60 + float(r.replace(',', '.'))
def fmt(t):
    ms = round(t * 1000); h, ms = divmod(ms, 3600000); m, ms = divmod(ms, 60000); s, ms = divmod(ms, 1000)
    return f"{h:02}:{m:02}:{s:02}{'.' if vtt else ','}{ms:03}"
cues = []
for b in open(path).read().split('\n\n'):
    if '-->' not in b: continue
    lines = b.strip().split('\n'); i = [k for k, l in enumerate(lines) if '-->' in l][0]
    a, z = [ts(x.strip()) for x in lines[i].split('-->')]
    if a >= at - 1e-6: a, z = a + shift, z + shift
    cues.append((a, z, '\n'.join(lines[i + 1:])))
for c in sys.argv[4:]:
    a, z, text = c.split('|', 2); cues.append((float(a), float(z), text.replace('\\n', '\n')))
cues.sort()
out = [('' if vtt else f"{n}\n") + f"{fmt(a)} --> {fmt(z)}\n{t}" for n, (a, z, t) in enumerate(cues, 1)]
open(path, 'w').write(('WEBVTT\n\n' if vtt else '') + '\n\n'.join(out) + '\n')
print(path, len(cues))
