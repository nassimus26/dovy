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
 "night": (0.5, 1.3, [("work", "Every night, a program adds up the sales of the day. It downloads them, adds them up, and sends a report.", 0.45),
  ("dies", "One night, the machine dies in the middle.", 0.4), ("what", "Which steps were done? Which ones must run again? In the morning, nobody knows.", 0)]),
 "usual": (0.5, 1.3, [("more", "So teams install a workflow platform. A scheduler, an executor, workers, and a web server, all running beside your program.", 0.45),
  ("cost", "It works. But now, you must keep the platform running too.", 0)]),
 "meet": (0.6, 1.3, [("meet", "Meet Dovy-Flow.", 0.5), ("all", "Your work becomes a graph of steps, and each step waits for the ones before it.", 0.45),
  ("home", "There is no server to install. It runs inside your own program, and keeps its state in your own database.", 0)]),
 "code": (0.5, 1.3, [("write", "You write the steps in Dovy. Each one gets the results of the steps before it, with their types.", 0.45),
  ("typo", "Misspell a step, and it does not compile. And a flow can never wait for itself.", 0)]),
 "start": (0.5, 1.3, [("cron", "It runs at three in the morning, or when something happens: a new file, a new row, a message, or the end of another flow.", 0.45),
  ("once", "Each event starts one run, and only one, even after a crash.", 0)]),
 "each": (0.5, 1.3, [("each", "One step can run for every item of a list. Every shop, or every file, on all your machines at the same time.", 0.45),
  ("limit", "And if an old server can only take three calls at once, you say so, and all your machines respect it.", 0)]),
 "fail": (0.5, 1.3, [("fail", "A step fails? It is tried again, after a delay that grows each time. The other steps keep their results.", 0)]),
 "die": (0.5, 1.3, [("die", "A machine dies in the middle of a step. Thirty seconds later, another one takes the step, and the run goes on.", 0.45),
  ("pay", "And when the step writes to that same database, its work and its end can be saved together. One payment, never two.", 0)]),
 "ask": (0.5, 1.3, [("ask", "Some steps need a person. The flow asks its question, and waits for a yes or a no.", 0.45),
  ("wait", "It can wait for days, and no worker is held meanwhile.", 0)]),
 "py": (0.5, 1.2, [("py", "Already have a script? A step can be a Python program, or any other program. The last line it prints is its result.", 0)]),
 "web": (0.5, 1.4, [("see", "You follow everything in your browser: what is running, what is waiting, and what has failed.", 0.45),
  ("run", "Open a run, and every step shows its time, its result, or its error.", 0.45), ("who", "And you decide who may look, and who may press the buttons.", 0)]),
 "past": (0.5, 1.3, [("dates", "A whole week was missed? Run the past dates, several at once.", 0.45),
  ("again", "You corrected a mistake? Start again from that step. Everything done before it is kept.", 0)]),
 "fast": (0.5, 1.4, [("two", "Two hundred tiny steps, side by side, take less than half a second. Airflow needs more than thirty, because it starts a process for each step.", 0.45),
  ("fair", "When your steps run for minutes, the difference is small.", 0)]),
 "test": (0.5, 1.3, [("break", "And we do our best to break it. Workers killed, networks cut, and clocks that are wrong, over hundreds of runs.", 0.45),
  ("none", "Nothing was lost, and nothing was saved twice.", 0)]),
 "eco": (0.5, 1.3, [("alone", "Dovy-Flow is one block of a whole ecosystem, all built on the Dovy language.", 0.45),
  ("db", "Dovy-DB keeps every kind of data, and Dovy-Cache answers Redis clients.", 0.45), ("msg", "Dovy-Broker carries the messages, and Dovy-Streaming calculates on them.", 0.45), ("ai", "Dovy-AI trains the models, and Dovy-UI draws the screens.", 0)]),
 "close": (0.6, 2.6, [("name", "Dovy-Flow. Work that finishes, whatever crashes.", 0.4), ("try", "It is in development now. Follow it, at dovy dot c c.", 0)]) }
timing, T = {}, f"{out}/timing.js"
if only and os.path.exists(T): timing = json.loads(open(T).read()[len("const TIMING = "):])
for scene, (before, after, L) in S.items():
    if only and scene not in only: continue
    made = {}
    if scene == "meet":        # after a sentence that is thrown away, the greeting has the narrator's pitch
        _, s = part("Nobody knows which steps were done.", "Meet Dovy-Flow. " + L[1][1]); e = np.convolve(np.abs(s), np.ones(480) / 480, "same")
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
