"""subs_mobile.py: run in the phone's WORK (with timing.js), writes mobile.srt and mobile.vtt: the subtitles of
presentation-mobile with the new scenes. SPANS are the cuts given to cutmulti.py, with the scenes put there."""
import json, os, re
T = json.loads(open("timing.js").read()[15:]); T["ideas"] = {"frames": 168, "at": {}}
SPANS = [
 (24.2, 24.2, {"more": {"smart": "And its compiler does more than check types:\nit proves what your code already says.", "then": "Then it removes the useless checks,\nso your program runs faster."}}),
 (39.7, 39.7, {
  "proof": {"type": "Give a type its rule: what a port can be.", "test": "You test the number once,\nand the compiler knows it is a port.", "bad": "Pass one that cannot exist,\nand the program does not compile."},
  "needs": {"say": "A function can say what it needs, in plain Dovy.", "draft": "Ship a draft, and the compiler refuses,\nbefore anything runs.", "finds": "You write the rule, and the compiler\nfinds the proof by itself, in every build."},
  "gone": {"once": "And what is proved is not checked again.", "never": "This test can never be true: the compiler\ntells you, and dovy fix removes it.", "less": "Fewer tests at run time means faster execution."}}),
 (43.3, 47.5, {"ideas": {}}),
 (64.666667, 67.8, {"locks": {"trace": "The compiler even traces how your code\ntakes its locks.", "cycle": "Five of these classes can wait for each other\nin a circle. Can you spot them?", "stop": "Dovy can. It shows the cycle,\nand refuses to compile it."}}),
 (95.6, 98.666667, {"tools": {"keep": "And you keep pandas, plots, Jupyter,\nand many others."}}),
 (296.633333, 302.6, {"close": {"read smart": "Readable code. Smart compiler.", "speed eco": "Native speed. Large ecosystem.", "try": "Try Dovy."}})]
sec = lambda s: sum(float(x) * k for x, k in zip(s.replace(",", ".").split(":"), (3600, 60, 1)))
def stamp(t, dot): ms = round(t * 1000); return f"{ms // 3600000:02}:{ms // 60000 % 60:02}:{ms // 1000 % 60:02}{dot}{ms % 1000:03}"
cues, shift, left = [], 0, []
srt = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../presentation-mobile.srt")
for block in re.split(r"\n\s*\n", open(srt).read().strip()):
    lines = block.split("\n"); a, b = (sec(x.strip()) for x in lines[1].split("-->")); left.append((a, b, "\n".join(lines[2:])))
for a, b, scenes in SPANS:
    cues += [(x + shift, y + shift, t) for x, y, t in left if x < a - 0.01]; left = [c for c in left if c[0] >= b - 0.01]
    at = a + shift
    for name, lines in scenes.items():
        for keys, text in lines.items():
            k = keys.split(); cues.append((at + T[name]["at"][k[0]][0], at + T[name]["at"][k[-1]][1], text))
        at += T[name]["frames"] / 30
    shift = at - b
cues += [(x + shift, y + shift, t) for x, y, t in left]; assert all(p[1] <= q[0] + 0.01 for p, q in zip(cues, cues[1:])), "cues overlap"
open("mobile.srt", "w").write("\n\n".join(f"{i}\n{stamp(a, ',')} --> {stamp(b, ',')}\n{t}" for i, (a, b, t) in enumerate(cues, 1)) + "\n")
open("mobile.vtt", "w").write("WEBVTT\n\n" + "\n\n".join(f"{stamp(a, '.')} --> {stamp(b, '.')}\n{t}" for a, b, t in cues) + "\n")
print(len(cues), "cues, the video lasts", round(302.6 + shift, 2), "s")
