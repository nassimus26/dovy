import re, sys
def ts(s): h,m,r=re.split(r'[:]',s,2); r=r.replace(',','.'); return int(h)*3600+int(m)*60+float(r)
def fmt(t,vtt):
    ms=round(t*1000); h,ms=divmod(ms,3600000); m,ms=divmod(ms,60000); s,ms=divmod(ms,1000)
    return f"{h:02}:{m:02}:{s:02}{'.' if vtt else ','}{ms:03}"
path=sys.argv[1]; vtt=path.endswith('.vtt')
# inserts: (t, dur, text); drop: substrings of badge cues to remove
ins=eval(sys.argv[2]); drop=eval(sys.argv[3])
txt=open(path).read()
head='WEBVTT\n\n' if vtt else ''
blocks=[b for b in txt.split('\n\n') if '-->' in b]
cues=[]
for b in blocks:
    lines=b.strip().split('\n'); i=[k for k,l in enumerate(lines) if '-->' in l][0]
    a,z=[x.strip() for x in lines[i].split('-->')]; body='\n'.join(lines[i+1:])
    if any(d in body for d in drop): continue
    cues.append([ts(a),ts(z),body])
def shift(t):
    return t+sum(d for (p,d,_) in ins if t>=p-1e-6)
out=[[shift(a),shift(z),b] for a,z,b in cues]
for p,d,text in ins:
    before=sum(dd for (pp,dd,_) in ins if pp<p)
    out.append([p+before+0.25,p+before+d-0.15,text])
out.sort()
res=[]
for n,(a,z,b) in enumerate(out,1):
    res.append(('' if vtt else f"{n}\n")+f"{fmt(a,vtt)} --> {fmt(z,vtt)}\n{b}")
open(path,'w').write(head+'\n\n'.join(res)+'\n')
print(path,len(cues),'->',len(res))
