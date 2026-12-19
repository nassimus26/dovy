"""Voice a line clause by clause with Brian (he guesses the language per request), joined with short pauses."""
import asyncio, json, sys, re, subprocess, edge_tts, numpy as np, io
V = "en-US-BrianMultilingualNeural"; SR = 48000
src, out, keys = sys.argv[1], sys.argv[2], sys.argv[3:]
lines = json.load(open(src))
async def say(t):
    for a in range(5):
        try:
            b = b"".join([c["data"] async for c in edge_tts.Communicate(t, V).stream() if c["type"] == "audio"])
            if b: break
        except Exception: await asyncio.sleep(2)
    r = subprocess.run(["ffmpeg","-v","error","-i","pipe:0","-af","silenceremove=start_periods=1:start_threshold=-50dB,areverse,silenceremove=start_periods=1:start_threshold=-50dB,areverse","-f","f32le","-ar",str(SR),"-ac","1","pipe:1"], input=b, capture_output=True, check=True)
    return np.frombuffer(r.stdout, np.float32)
async def one(k):
    t = lines[k].replace("differentiation", "differensheeayshun")
    raw = [p for p in re.split(r"(?<=[،:.؟?])\s+", t) if p.strip()]
    parts = []   # keep clauses long enough for the voice to hear Arabic: join short ones to the next
    for p in raw:
        if parts and len(re.findall(r"[\u0621-\u064A]+", parts[-1])) < 4 and parts[-1][-1] not in ".؟?":
            parts[-1] += " " + p
        else: parts.append(p)
    pcs = []
    for p in parts:
        x = await say(p); pause = 0.32 if p[-1] in ".؟?:" else 0.18
        pcs += [x, np.zeros(int(pause * SR), np.float32)]
    y = np.concatenate(pcs[:-1])
    subprocess.run(["ffmpeg","-v","error","-y","-f","f32le","-ar",str(SR),"-ac","1","-i","pipe:0",f"{out}/{int(k):02d}.wav"], input=y.tobytes(), check=True)
async def main():
    sem = asyncio.Semaphore(4)
    async def g(k):
        async with sem: await one(k)
    await asyncio.gather(*(g(k) for k in keys))
asyncio.run(main())
