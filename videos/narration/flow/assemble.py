import re
b1=open('body1.js').read(); b2='\n'+open('body2.js').read()
def scene(src,n):
    i=src.index(f'\n {n}: {{')+1; m=re.compile(r'\n (\w+: \{ label|\};?\n|// )').search(src,i); return src[i:m.start() if m else len(src)].rstrip()+'\n\n'
code=scene(b1,'code')
code=code.replace('cap: [["write", "You write the steps in Dovy. Each one gets the results\\nof the steps before it, with their types."], ["typo", "Misspell a step, and it does not compile.\\nAnd a flow can never wait for itself."]]','cap: [["write", "And developers can write their flows in Dovy, in their own program.\\nMisspell a step, and it does not compile."]]')
code=code.replace('const w = A.write, y = A.typo,','const w0 = A.write, w = [w0[0], N(w0, .6)], y = [N(w0, .62), w0[1] + 0.6],').replace('fixd = N(y, .56), loop = N(y, .62)','fixd = 1e9, loop = 1e9').replace('t > ed && t < fixd','t > ed')
web=scene(b2,'web').replace("And you decide who may look, and who may press the buttons.","And you decide who may look, who may start a run,\\nand who may make flows.").replace('"may look and press"','"may make flows"').replace('"may only look"','"may start a run"').replace('["guest", "sees nothing", C.red, null, .72]','["guest", "may only look", C.mut, false, .72]')
A='[["ana", "may make flows", C.ok, true, .15], ["tom", "may start a run", "#7CB8FF", false, .5], ["guest", "may only look", C.mut, false, .72]]'
assert A in web, web[-900:]
web=web.replace(A,'[["guest", "may look", C.mut, false, .2], ["tom", "may start a run", "#7CB8FF", false, .45], ["ana", "may make flows", C.ok, true, .72]]')
web=web.replace("   if (pw > 0) [[","""   // the pointer opens a run
   { const k = io((t - u[0] + 1.1) / 0.8), px = mix(x + W * 0.62, x + W * 0.83, k), py = mix(y + h * 0.7, y + h * 0.45, k), hit = win1(t, u[0] - 0.3, u[0], 0.15); if (k > 0 && sw < 1) r += O(1 - sw, (hit > 0 ? `<circle cx="${r1(px)}" cy="${r1(py)}" r="24" fill="${F}" opacity="${(0.4 * hit).toFixed(2)}"/>` : "") + T(px, py, 1.15, POINTER)) }
   if (pw > 0) [[""",1)
new=open('new.js').read()
out=b1[:b1.index('\n night: {')+1]+new
for x in (scene(b2,'ask'),web,scene(b1,'start'),'\n'+open('body3.js').read(),code): out+=x
t=open('tail.js').read().replace('Work that finishes, whatever crashes."]','Draw your work, and it finishes, whatever crashes."]').replace('Work that finishes, ${em("whatever crashes.", F)}','Draw your work, and it finishes, ${em("whatever crashes.", F)}')
open('scenes.js','w').write(open('head.js').read()+out+t)
k=open('kit.js').read()
k=re.sub(r'ORDER = \[.*?\]','ORDER = ["want","meet","draw","kinds","try","both","script","back","home","many","node","pay","air","ask","web","start","code","eco","close"]',k,count=1,flags=re.S)
open('kit.js','w').write(k)
