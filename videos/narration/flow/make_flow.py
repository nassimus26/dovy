"""The voice of the Dovy-Flow video (30 December 2026): make_flow.py MODELS_DIR OUT_DIR [SCENE...]. The narrator and the
methods of make_smart.py: a line shorter than 48 letters is voiced in one breath with the line after it (before it, for
the last one) and parted at the silence, so it keeps the narrator's tone. Writes OUT_DIR/<scene>.wav, lines.json and timing.js."""
import json, os, subprocess, sys
import numpy as np, soundfile as sf
from kokoro_onnx import Kokoro
models, out, only = sys.argv[1], sys.argv[2], sys.argv[3:]
TEMPO = 1.06
k = Kokoro(f"{models}/kokoro-v1.0.onnx", f"{models}/voices-v1.0.bin")
R = 24000
say = lambda s: s.replace("Dovy-DB", "Dovy D B").replace("Dovy-", "Dovy ").replace("PostgreSQL", "Postgres").replace("SQL", "sequel")
def voice(text): return k.create(say(text), voice="af_heart", speed=1.0, lang="en-us")[0]
def level(x):
    n = len(x) // 480; w = np.sqrt((x[:n * 480].reshape(n, 480) ** 2).mean(1)); return 20 * np.log10(w[w > 0.02].mean())
def part(first, second):
    s = voice(first + " " + second); n = len(s) // 240
    quiet = np.sqrt((s[:n * 240].reshape(n, 240) ** 2).mean(1)) < 0.012
    guess = len(say(first)) / (len(say(first)) + len(say(second)) + 1) * n; runs, a = [], None
    for i, q in enumerate(list(quiet) + [False]):
        if q and a is None: a = i
        if not q and a is not None: runs.append((a, i)); a = None
    near = [x for x in runs if x[0] > 10 and x[1] < n - 10 and abs((x[0] + x[1]) / 2 - guess) < n * 0.17]
    a, b = max(near, key=lambda x: x[1] - x[0])
    assert b - a >= 10, "no silence of 0.1 s to cut at: " + first
    f = np.linspace(0, 1, 240, dtype="float32"); one, two = s[:(a + 4) * 240].copy(), s[max(a, b - 4) * 240:].copy()
    one[-240:] *= f[::-1]; two[:240] *= f
    print("   parted", first[:26], "| silence", (b - a) / 100, "levels", round(float(level(one)), 1), round(float(level(two)), 1))
    return one, two
S = {
 "want": (0.3, 0.6, [("work", "Every night, the sales of all the shops must be added up. Let us make that a flow.", 0)]),
 "meet": (0.3, 1.9, [("meet", "Meet Dovy-Flow.", 1.35), ("all", "Draw your flow, publish it, and it runs on its own.", 0)]),
 "draw": (0.3, 3.0, [("drag", "Drag a step onto the drawing: call a service, run a query, or send a mail.", 0.3),
  ("set", "Its settings open beside it, and a red mark says what is missing.", 0.3),
  ("pull", "Then pull a line to the next step, to say what waits for what.", 0)]),
 "kinds": (0.3, 0.7, [("many", "Every step can be of another kind. A service, a database, a mail, or a question to a person.", 0.3),
  ("dovy", "A script in Dovy, for your own logic, typed right there. It reaches only what you allow. Or a program in Python.", 0)]),
 "try": (0.3, 0.8, [("when", "Choose when it runs, and try it, before anyone depends on it. Every step shows its state, right on the drawing.", 0.3),
  ("pub", "It works? Publish it. From now on, it runs on its own.", 0)]),
 "both": (0.3, 1.9, [("code", "While you draw, the same flow is written beside it, as a script.", 0)]),
 "script": (0.3, 3.1, [("open", "Need more? Open the code editor, to change your flow or write a new one from zero.", 0.3),
  ("shop", "Here, every shop has its step. Add a shop to the list, and one more step appears.", 0.3), ("bad", "And if you make a mistake, you see it at its line.", 0)]),
 "back": (0.3, 1.5, [("ver", "Change a flow while it is at work. The runs that have started finish with their own version, and you can always go back to an older one.", 0)]),
 "air": (0.3, 0.7, [("air", "Airflow's own interface shows the flows, starts them, and runs past dates. But a new flow is a Python file, that someone must write and install.", 0.28),
  ("here", "Here, you draw it, and it is ready.", 0)]),
 "ask": (0.3, 1.2, [("ask", "Some steps need a person. The flow asks its question, and waits for a yes or a no.", 0.28),
  ("wait", "It can wait for days, and no worker is held meanwhile.", 0)]),
 "web": (0.3, 0.7, [("see", "You follow everything as it happens: what is running, what is waiting, and what has failed.", 0.28),
  ("run", "Open a run, and every step shows its time, its result, or its error.", 0.28), ("who", "And you decide who may look, who may start a run, and who may make flows.", 0)]),
 "start": (0.3, 1.5, [("cron", "It runs at three in the morning, or when something happens: a new file, a new row, a message, or the end of another flow.", 0.28),
  ("once", "Each event starts one run, and only one, even after a crash.", 0)]),
 "many": (0.3, 1.1, [("two", "The machines share the steps, and there is no master.", 0.3), ("die", "One dies in the middle of a step. Thirty seconds later, another one takes the step, and the run finishes.", 0)]),
 "node": (0.3, 0.9, [("node", "The database can lose a machine too. With Dovy-DB on three nodes, the others go on, and so do your runs.", 0)]),
 "pay": (0.3, 0.8, [("pay", "And when a step writes to that same database, its work and its end can be saved together. One payment, never two.", 0)]),
 "code": (0.3, 0.7, [("write", "And developers can write their flows in Dovy, in their own program. Misspell a step, and it does not compile.", 0)]),
 "home": (0.3, 0.8, [("small", "For a small job, there is nothing more to install. It runs inside your own program, with one database.", 0.28), ("big", "For a company, it is a service of its own, on several machines, with a replicated database. And the flows stay the same.", 0)]),
 "eco": (0.3, 0.9, [("alone", "Dovy-Flow is one block of a whole ecosystem, all built on the Dovy language.", 0.28),
  ("db", "Dovy-DB keeps every kind of data, and Dovy-Cache answers Redis clients.", 0.28), ("msg", "Dovy-Broker carries the messages, and Dovy-Streaming calculates on them.", 0.28), ("ai", "Dovy-AI trains the models, and Dovy-UI draws the screens.", 0)]),
 "close": (0.3, 2.0, [("name", "Dovy-Flow. Draw your work, and it finishes, whatever crashes.", 0.28), ("try", "Follow it, at dovy dot c c.", 0)]) }
timing, T = {}, f"{out}/timing.js"
if only and os.path.exists(T): timing = json.loads(open(T).read()[len("const TIMING = "):])
for scene, (before, after, L) in S.items():
    if only and scene not in only: continue
    made = {}
    if scene == "meet":        # after a sentence that is thrown away, the greeting has the narrator's pitch
        _, s = part("For the smallest change, it all starts again.", "Meet Dovy-Flow. " + L[1][1]); e = np.convolve(np.abs(s), np.ones(480) / 480, "same")
        q = e < 0.008; best = max(((i, j) for i, j in (lambda d: zip(np.where(d == 1)[0], np.where(d == -1)[0]))(np.diff(np.r_[0, q[int(.6 * R):int(2.2 * R)], 0].astype(int)))), key=lambda x: x[1] - x[0])
        c = int(.6 * R) + (best[0] + best[1]) // 2; made = {"meet": s[:c].copy(), "all": s[c:].copy()}; print("   meet cut", c / R, (best[1] - best[0]) / R)
    for i, (n, text, _) in enumerate(L):
        if n in made: continue
        if len(text) < 48:
            if i + 1 < len(L): made[n], made[L[i + 1][0]] = part(text, L[i + 1][1])
            else: made[n] = part(L[i - 1][1], text)[1]
        else: made[n] = voice(text)
    t, at, parts = before, {}, []
    for n, text, pause in L:
        sf.write(f"{out}/_1.wav", made[n], R)
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", f"{out}/_1.wav", "-af", f"atempo={TEMPO}", f"{out}/_2.wav"], check=True)
        s, r = sf.read(f"{out}/_2.wav", dtype="float32")
        w = np.where(np.abs(s) > 0.01)[0]; s = s[max(0, w[0] - 720):w[-1] + 1900]      # no silence of the model's own around a line
        at[n] = [round(t, 3), round(t + len(s) / R, 3)]; parts += [s, np.zeros(int(pause * R), dtype="float32")]; t += len(s) / R + pause
    sf.write(f"{out}/{scene}.wav", np.concatenate(parts), R)
    timing[scene] = {"frames": round((t + after) * 30), "voice": before, "at": at}; print(scene, timing[scene]["frames"] / 30)
open(T, "w").write("const TIMING = " + json.dumps(timing) + "\n")
json.dump({s: [[n, t] for n, t, _ in L] for s, (_, _, L) in S.items()}, open(f"{out}/lines.json", "w"))
print("total", sum(x["frames"] for x in timing.values()) / 30)
