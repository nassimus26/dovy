"""subs_smart.py: run in WORK (with timing.js), writes preview.srt, the subtitles of the video with the new scenes."""
import json,os,re,subprocess,sys
D=os.path.dirname(os.path.dirname(os.path.abspath(__file__))); T=json.loads(open('timing.js').read()[15:])
# the published subtitles without the closing slide, which is new
c=open(D+'/../Dovy-Presentation.srt').read().split('\n\n')
assert c[-3].startswith('96\n00:09:54,533')
open('preview.srt','w').write('\n\n'.join(c[:-3])+'\n')
def cue(sc,a,b,base,text): return f"{base+T[sc]['at'][a][0]:.3f}|{base+T[sc]['at'][b][1]:.3f}|{text}"
m=13.4
subprocess.run(['python3',f'{D}/replacecue.py','preview.srt','13.4','27.1',str(T["meet"]["frames"]/30),cue('meet','meet','meet',m,'Meet Dovy.')],check=True)
b=83.033333+T["meet"]["frames"]/30-13.7; p=b; n=p+T["proof"]["frames"]/30; g=n+T["needs"]["frames"]/30
L=sum(T[k]["frames"] for k in ("proof","needs","gone"))/30
# the savings slide, 83.033-88.767 of the published file, leaves with its two lines
subprocess.run(['python3',f'{D}/replacecue.py','preview.srt',str(b),str(b+172/30),str(L),cue('proof','ask','ask',p,'What if one simple test was proof enough?')],check=True)
subprocess.run(['python3',f'{D}/addcues.py','preview.srt','99999','0',
 cue('meet','what','what',m,'Simple to write and easy to read, with the full\\npower of a low-level language, and the speed of C.'),
 cue('meet','smart','smart',m,'And its compiler does more than check types:\\nit proves what your code already says.'),
 cue('meet','then','then',m,'Then it removes the useless checks,\\nso your program runs faster.'),
 cue('meet','who','who',m,'Built for mathematicians, data scientists,\\nAI developers, and many others.'),
 cue('proof','type','type',p,'Give a type its rule: what a port can be.'),
 cue('proof','test','test',p,'You test the number once,\\nand the compiler knows it is a port.'),
 cue('proof','bad','bad',p,'Pass one that cannot exist,\\nand the program does not compile.'),
 cue('needs','say','say',n,'A function can say what it needs, in plain Dovy.'),
 cue('needs','paid','paid',n,'This one ships an order only if it is paid.'),
 cue('needs','draft','draft',n,'Ship a draft, and the compiler refuses,\\nbefore anything runs.'),
 cue('needs','plain','plain',n,'No second language to learn,\\nand no proof to write by hand.'),
 cue('needs','finds','finds',n,'You write the rule, and the compiler\\nfinds the proof by itself, in every build.'),
 cue('gone','once','once',g,'And what is proved is not checked again.'),
 cue('gone','team','team',g,'A team is never empty, so reading its first name\\nneeds no check, and none is left in the program.'),
 cue('gone','never','fix',g,'This test can never be true.\\nThe compiler tells you, and dovy fix removes it.'),
 cue('gone','less','less',g,'Fewer tests at run time means faster execution.')],check=True)
x=96.2+T["meet"]["frames"]/30-13.7+L-172/30     # "Modern ideas. One language." stays 1.4 s longer
subprocess.run(['python3',f'{D}/addcues.py','preview.srt',str(x-0.1),'1.4'],check=True)
z=x-96.2+1.4+146.2; o=T["locks"]["frames"]/30-192/30     # "Beyond type checks."
subprocess.run(['python3',f'{D}/replacecue.py','preview.srt',str(z),str(z+192/30),str(T["locks"]["frames"]/30),
 cue('locks','trace','trace',z,'The compiler even traces how your code\ntakes its locks.')],check=True)
subprocess.run(['python3',f'{D}/addcues.py','preview.srt','99999','0',
 cue('locks','cycle','cycle',z,'Five of these classes can wait for each other in a\ncircle, and freeze your program. Can you spot them?'),
 cue('locks','stop','stop',z,'Dovy can. It refuses to compile, shows the cycle,\nand tells you how to fix it.')],check=True)
y=o+x-96.2+1.4+175.3; d=T["tools"]["frames"]/30-176/30     # the sentence on the tools, said again with "and many others"
subprocess.run(['python3',f'{D}/replacecue.py','preview.srt',str(y),str(y+176/30),str(T["tools"]["frames"]/30),
 cue('tools','keep','keep',y,'And because you keep your tools: NumPy, pandas,\nSciPy, matplotlib, Jupyter, and many others.')],check=True)
e=o+d+1.4+594.333333+T["meet"]["frames"]/30-13.7+L-172/30
subprocess.run(['python3',f'{D}/addcues.py','preview.srt','99999','0',
 cue('close','read','smart',e,'Readable code. Smart compiler.'),
 cue('close','speed','eco',e,'Native speed. Large ecosystem.'),
 cue('close','try','try',e,'Try Dovy.')],check=True)
print(e,b,n,g,g+T["gone"]["frames"]/30)
