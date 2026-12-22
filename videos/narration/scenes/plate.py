import numpy as np
from PIL import Image, ImageFilter
p=np.asarray(Image.open('plate.png').convert('RGB')).astype(float)
H,W,_=p.shape
mask=np.zeros((H,W),bool)
for x0,y0,x1,y1 in [(1480,80,1840,125),(70,320,960,620),(900,250,1840,800)]:
    mask[y0:y1,x0:x1]=True
# smooth background: median-ish blur removes dots
sm=np.asarray(Image.fromarray(p.astype(np.uint8)).filter(ImageFilter.MedianFilter(9))).astype(float)
# harmonic fill at 1/4 scale
f=4; h,w=H//f,W//f
small=sm.reshape(h,f,w,f,3).mean((1,3)); m=mask.reshape(h,f,w,f).any((1,3))
# init masked cells by interpolating each row between unmasked neighbours
for c in range(3):
    s=small[...,c]
    for yy in range(h):
        row=m[yy]
        if row.any() and (~row).any():
            xs=np.arange(w); s[yy,row]=np.interp(xs[row],xs[~row],s[yy,~row])
for c in range(3):
    s=small[...,c]
    for it in range(4000):
        n=(np.roll(s,1,0)+np.roll(s,-1,0)+np.roll(s,1,1)+np.roll(s,-1,1))/4
        s[m]=n[m]
    small[...,c]=s
big=np.asarray(Image.fromarray(np.clip(small,0,255).astype(np.uint8)).resize((W,H),Image.BICUBIC)).astype(float)
# dot tile from clean area: D = p - sm, aligned to 54 grid, region x 1188..1188+54*8, y 864..? use top-left clean area
tile=np.zeros((54,54,3)); cnt=0
for gy in range(4,8):        # rows 216..432 (left side clean?)
    for gx in range(1,8):
        y,x=gy*54-27,gx*54-27
        if mask[y:y+54,x:x+54].any(): continue
        tile+= (p-sm)[y:y+54,x:x+54]; cnt+=1
tile/=cnt; print('tiles',cnt, tile.max())
dots=np.tile(tile,(H//54+2,W//54+2,1))
off=27
dots=dots[off:off+H, off:off+W]  # tile origin at -27
fill=big+dots
out=p.copy(); out[mask]=fill[mask]
# caption box interior
out[872:1012,110:1810]=(8,20,35)
# progress line redrawn later; clear it to base
out[168:172,100:1820]=(35,62,88)
Image.fromarray(np.clip(out,0,255).astype(np.uint8)).save('plate_clean.png')
Image.fromarray(np.clip(out,0,255).astype(np.uint8)).resize((960,540)).save('plate_clean_s.png')
