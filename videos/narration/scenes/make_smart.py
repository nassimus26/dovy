"""The voice lines of the smart compiler's scenes (28 December 2026): make_smart.py MODELS_DIR OUT_DIR [TEMPO [mobile]].
Each sentence is voiced on its own; the pauses are set here. TEMPO (1.0837, the desktop video's speed) is applied with
ffmpeg's atempo, since these scenes are cut into the published file. Writes OUT_DIR/<scene>.wav and OUT_DIR/timing.js,
which holds when each sentence starts and how long the scene lasts: `smart.html` draws from it."""
import json, subprocess, sys
import numpy as np, soundfile as sf
from kokoro_onnx import Kokoro
models, out = sys.argv[1], sys.argv[2]
tempo = float(sys.argv[3]) if len(sys.argv) > 3 else 1.0837
k = Kokoro(f"{models}/kokoro-v1.0.onnx", f"{models}/voices-v1.0.bin")
def level(x):
    """The loudness of the words, in dB: the mean of the 20 ms windows that are not silent."""
    n = len(x) // 480; w = np.sqrt((x[:n * 480].reshape(n, 480) ** 2).mean(1)); return 20 * np.log10(w[w > 0.02].mean())
def voice(text, speed=1.0):
    return k.create(text, voice="af_heart", speed=speed, lang="en-us")
def pair(first, second):
    """Two sentences voiced in one breath, then parted at the longest silence near the end of the first. The model
    picks its tone by the length of the text, so a few words voiced alone are louder and higher than the narration."""
    s, r = voice(first + " " + second)
    n = len(s) // 240; quiet = np.sqrt((s[:n * 240].reshape(n, 240) ** 2).mean(1)) < 0.012
    guess = len(first) / (len(first) + len(second) + 1) * n
    runs, a = [], None
    for i, q in enumerate(list(quiet) + [False]):
        if q and a is None: a = i
        if not q and a is not None: runs.append((a, i)); a = None
    a, b = max((x for x in runs if x[0] > 10 and abs((x[0] + x[1]) / 2 - guess) < n * 0.15), key=lambda x: x[1] - x[0])
    assert b - a >= 10, "no silence of 0.1 s to cut at: a shorter one can be inside a word"
    f = np.linspace(0, 1, 240, dtype="float32")
    one, two = s[:(a + 3) * 240].copy(), s[max(a, b - 3) * 240:].copy()
    one[-240:] *= f[::-1]; two[:240] *= f
    print("   parted", first[:12], "|", round(len(one) / r, 2), "silence", round((b - a) / 100, 2), "levels", round(float(level(one)), 1), round(float(level(two)), 1))
    return one, two, r
def greeting(second):
    """"Meet Dovy." and the sentence after it. Voiced alone, or first in a text, the greeting is 2 dB louder and up to
    50 Hz higher than the narration (the owner: "i have the feeling that the Meet dovy has not been generated the same
    voice"). Here it is voiced after the video's sentence before it, which is thrown away, with a dash after it: its
    pitch and its loudness are then the narrator's."""
    s, r = voice("In Dovy, the same function takes two lines, and stays fast and memory-safe. Meet Dovy \u2014 " + second)
    e = np.convolve(np.abs(s), np.ones(480) / 480, "same")
    quiet = lambda a, b: int(a * r) + int(e[int(a * r):int(b * r)].argmin())
    # the end of the silence before "Meet", then the quietest moment between "Dovy" and the next word
    a = quiet(5.0, 5.75); a += int(np.argmax(e[a:] > 0.01)) - 480
    b = quiet(a / r + 0.45, a / r + 1.0)
    f = np.linspace(0, 1, 240, dtype="float32")
    one, two = s[a:b].copy(), s[b:].copy()
    one[:240] *= f; one[-240:] *= f[::-1]; two[:240] *= f; one *= 0.84
    print("   greeting", round(a / r, 2), round(b / r, 2), "levels", round(float(level(one)), 1), round(float(level(two)), 1))
    return one, two, r
def take(texts):
    """Several short lines voiced in one take, parted at the longest silences between them."""
    s, r = voice(" ".join(texts))
    n = len(s) // 240; quiet = np.sqrt((s[:n * 240].reshape(n, 240) ** 2).mean(1)) < 0.012
    runs, a = [], None
    for i, q in enumerate(list(quiet) + [False]):
        if q and a is None: a = i
        if not q and a is not None: runs.append((a, i)); a = None
    runs = sorted(sorted((x for x in runs if 10 < x[0] and x[1] < n - 20), key=lambda x: x[0] - x[1])[:len(texts) - 1])
    assert all(b - a >= 10 for a, b in runs), "no silence of 0.1 s to cut at"
    ends = [0] + [(a + b) // 2 * 240 for a, b in runs] + [len(s)]
    print("   parted at", [(a / 100, b / 100) for a, b in runs])
    return [s[x:y] for x, y in zip(ends, ends[1:])], r
# scene: (seconds before the voice, seconds after it, [(name, sentence, pause after it, speed)])
scenes = {
 "meet": (0.5, 0.9, [
  ("meet", "Meet Dovy.", 0.6, 1.0),
  ("what", "Simple to write and easy to read, with the full power of a low-level language, and the speed of C.", 0.6, 1.0),
  ("smart", "And its compiler does more than check types: it proves what your code already says.", 0.45, 1.0),
  ("then", "Then it removes the useless checks, so your program runs faster.", 0.7, 1.0),
  # One take, with no cut: the dots give the pause before the last words (the owner: "it says AI devlo ... pers",
  # when they were cut apart in the middle of a word).
  ("who", "Built for mathematicians, data scientists, AI developers... and many others.", 0, 1.0)]),
 "proof": (0.5, 1.1, [
  ("ask", "What if one simple test was proof enough?", 0.5, 1.0),
  ("type", "Give a type its rule: what a port can be.", 0.45, 1.0),
  ("test", "You test the number once, and the compiler knows it is a port.", 0.6, 1.0),
  ("bad", "Pass one that cannot exist, and the program does not compile.", 0, 1.0)]),
 "needs": (0.5, 1.1, [
  ("say", "A function can say what it needs, in plain Dovy.", 0.45, 1.0),
  ("paid", "This one ships an order only if it is paid.", 0.5, 1.0),
  ("draft", "Ship a draft, and the compiler refuses, before anything runs.", 0.55, 1.0),
  ("plain", "No second language to learn, and no proof to write by hand.", 0.5, 1.0),
  ("finds", "You write the rule, and the compiler finds the proof by itself, in every build.", 0, 1.0)]),
 "gone": (0.5, 1.2, [
  ("once", "And what is proved is not checked again.", 0.45, 1.0),
  ("team", "A team is never empty, so reading its first name needs no check, and none is left in the program.", 0.55, 1.0),
  ("never", "This test can never be true. The compiler tells you,", 0.15, 1.0),
  ("fix", "and dovy fix removes it.", 0.5, 1.0),
  ("less", "Fewer tests at run time means faster execution.", 0, 1.0)]),
 # The last sentence of "Why Dovy for math and data?", so that the list of tools does not sound closed (the owner).
 "tools": (0.2, 0.75, [
  ("keep", "And because you keep your tools: NumPy, pandas, SciPy, matplotlib, Jupyter, and many others.", 0, 1.0)]),
 # "Beyond type checks.", in place of a slide the owner found empty: eleven classes, twenty calls,
 # one cycle of five, refused by the compiler.
 "locks": (0.25, 0.8, [
  ("trace", "The compiler even traces how your code takes its locks.", 0.35, 1.0),
  ("cycle", "Five of these classes can wait for each other in a circle, and freeze your program. Can you spot them?", 0.5, 1.0),
  ("stop", "Dovy can. It refuses to compile, shows the cycle, and tells you how to fix it.", 0, 1.0)]),
 # The closing slide, with the compiler added at the owner's request.
 "close": (0.5, 1.3, [
  ("read", "Readable code.", 0.05, 1.0),
  ("smart", "Smart compiler.", 0.05, 1.0),
  ("speed", "Native speed.", 0.05, 1.0),
  ("eco", "Large ecosystem.", 0.3, 1.0),
  ("try", "Try Dovy.", 0, 1.0)]),
}
# The phone's shorter lines: make_smart.py MODELS WORK 1.0 mobile. `more` follows the published "Meet Dovy".
if sys.argv[4:] == ["mobile"]:
    scenes = {
     "more": (0.4, 0.7, [
      ("smart", "And its compiler does more than check types: it proves what your code already says.", 0.45, 1.0),
      ("then", "Then it removes the useless checks, so your program runs faster.", 0, 1.0)]),
     "proof": (0.5, 0.8, [
      ("type", "Give a type its rule: what a port can be.", 0.45, 1.0),
      ("test", "You test the number once, and the compiler knows it is a port.", 0.45, 1.0),
      ("bad", "Pass one that cannot exist, and the program does not compile.", 0, 1.0)]),
     "needs": (0.5, 0.8, [
      ("say", "A function can say what it needs, in plain Dovy.", 0.45, 1.0),
      ("draft", "Ship a draft, and the compiler refuses, before anything runs.", 0.45, 1.0),
      ("finds", "You write the rule, and the compiler finds the proof by itself, in every build.", 0, 1.0)]),
     "gone": (0.5, 1.0, [
      ("once", "And what is proved is not checked again.", 0.45, 1.0),
      ("never", "This test can never be true: the compiler tells you, and dovy fix removes it.", 0.45, 1.0),
      ("less", "Fewer tests at run time means faster execution.", 0, 1.0)]),
     "locks": (0.25, 0.8, [
      ("trace", "The compiler even traces how your code takes its locks.", 0.35, 1.0),
      ("cycle", "Five of these classes can wait for each other in a circle. Can you spot them?", 0.5, 1.0),
      ("stop", "Dovy can. It shows the cycle, and refuses to compile it.", 0, 1.0)]),
     "tools": (0.35, 0.9, [
      ("keep", "And you keep pandas, plots, Jupyter, and many others.", 0, 1.0)]),
     "close": (0.5, 1.5, scenes["close"][2])}
timing = {}
for scene, (before, after, lines) in scenes.items():
    parts, t, at = [], before, {}
    made = {}
    if scene == "meet":
        _, t2, t3, t4, _ = [l[1] for l in lines]
        made["meet"], made["what"], r = greeting(t2)
        made["smart"], made["then"], r = pair(t3, t4)
    if scene == "gone" and "fix" in [l[0] for l in lines]:
        made["never"], made["fix"], r = pair(lines[2][1], lines[3][1])
    if scene == "close":
        cut, r = take([l[1] for l in lines]); made = {l[0]: c for l, c in zip(lines, cut)}
    for name, text, pause, speed in lines:
        s = made[name] if name in made else voice(text, speed)[0]
        r = 24000
        sf.write(f"{out}/_1.wav", s, r)
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", f"{out}/_1.wav", "-af", f"atempo={1 if name == 'meet' else tempo}", f"{out}/_2.wav"], check=True)
        s, r = sf.read(f"{out}/_2.wav", dtype="float32")
        at[name] = [round(t, 3), round(t + len(s) / r, 3)]
        parts += [s, np.zeros(int(pause * r), dtype="float32")]
        t += len(s) / r + pause
    sf.write(f"{out}/smart-{scene}.wav", np.concatenate(parts), r)
    timing[scene] = {"frames": round((t + after) * 30), "voice": before, "at": at}
    print(scene, timing[scene])
open(f"{out}/timing.js", "w").write("const TIMING = " + json.dumps(timing) + "\n")
