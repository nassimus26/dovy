"""The voice lines of the smart compiler's scenes (28 December 2026): make_smart.py MODELS_DIR OUT_DIR [TEMPO].
Each sentence is voiced on its own; the pauses are set here. TEMPO (1.0837, the desktop video's speed) is applied with
ffmpeg's atempo, since these scenes are cut into the published file. Writes OUT_DIR/<scene>.wav and OUT_DIR/timing.js,
which holds when each sentence starts and how long the scene lasts: `smart.html` draws from it."""
import json, subprocess, sys
import numpy as np, soundfile as sf
from kokoro_onnx import Kokoro
models, out = sys.argv[1], sys.argv[2]
tempo = float(sys.argv[3]) if len(sys.argv) > 3 else 1.0837
k = Kokoro(f"{models}/kokoro-v1.0.onnx", f"{models}/voices-v1.0.bin")
# scene: (seconds before the voice, seconds after it, [(name, sentence, pause after it, speed)])
scenes = {
 "meet": (0.5, 0.9, [
  ("meet", "Meet Dovy.", 0.6, 1.0),
  ("what", "Simple to write and easy to read, with the full power of a systems language, and the speed of C.", 0.6, 1.0),
  ("smart", "And its compiler is smart: it proves what your code already says.", 0.7, 1.0),
  ("who", "Built for mathematicians, data scientists, AI developers,", 0.26, 1.0),
  ("many", "and many others.", 0, 0.88)]),
 "proof": (0.5, 1.1, [
  ("ask", "What if one simple test was proof enough?", 0.5, 1.0),
  ("type", "Give a type its rule: what a port can be.", 0.45, 1.0),
  ("test", "You test the number once, and the compiler knows it is a port.", 0.6, 1.0),
  ("bad", "Pass one that cannot exist, and the program does not compile.", 0, 1.0)]),
 "needs": (0.5, 1.1, [
  ("say", "A function can say what it needs, in plain Dovy.", 0.45, 1.0),
  ("paid", "This one ships an order only if it is paid.", 0.5, 1.0),
  ("draft", "Ship a draft, and the compiler refuses, before anything runs.", 0.55, 1.0),
  ("plain", "No second language to learn, and no proof to write by hand.", 0, 1.0)]),
 "gone": (0.5, 1.2, [
  ("once", "And what is proved is not checked again.", 0.45, 1.0),
  ("team", "A team is never empty, so reading its first name needs no check, and none is left in the program.", 0.55, 1.0),
  ("never", "This test can never be true. The compiler tells you,", 0.15, 1.0),
  ("fix", "and dovy fix removes it.", 0.5, 1.0),
  ("less", "Safer code, and less work for the machine.", 0, 1.0)]),
}
timing = {}
for scene, (before, after, lines) in scenes.items():
    parts, t, at = [], before, {}
    for name, text, pause, speed in lines:
        s, r = k.create(text, voice="af_heart", speed=speed, lang="en-us")
        sf.write(f"{out}/_1.wav", s, r)
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", f"{out}/_1.wav", "-af", f"atempo={tempo}", f"{out}/_2.wav"], check=True)
        s, r = sf.read(f"{out}/_2.wav", dtype="float32")
        at[name] = [round(t, 3), round(t + len(s) / r, 3)]
        parts += [s, np.zeros(int(pause * r), dtype="float32")]
        t += len(s) / r + pause
    sf.write(f"{out}/smart-{scene}.wav", np.concatenate(parts), r)
    timing[scene] = {"frames": round((t + after) * 30), "voice": before, "at": at}
    print(scene, timing[scene])
open(f"{out}/timing.js", "w").write("const TIMING = " + json.dumps(timing) + "\n")
