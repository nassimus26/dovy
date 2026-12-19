import asyncio, json, sys, edge_tts, subprocess
import os
VOICE = os.environ.get('VOICE', 'en-US-BrianMultilingualNeural')
src, out = sys.argv[1], sys.argv[2]
lines = json.load(open(src))
if len(sys.argv) > 3: lines = {k: v for k, v in lines.items() if k in sys.argv[3:]}
async def one(k, t):
    mp3 = f"{out}/{int(k):02d}.mp3"
    for attempt in range(4):
        try:
            await edge_tts.Communicate(t.replace("differentiation", "differensheeayshun"), VOICE).save(mp3); break
        except Exception as e:
            await asyncio.sleep(2)
    subprocess.run(["ffmpeg","-v","error","-y","-i",mp3,"-af","silenceremove=start_periods=1:start_threshold=-50dB,areverse,silenceremove=start_periods=1:start_threshold=-50dB,areverse","-ar","48000","-ac","1",f"{out}/{int(k):02d}.wav"],check=True)
async def main():
    sem = asyncio.Semaphore(4)
    async def g(k,t):
        async with sem: await one(k,t)
    await asyncio.gather(*(g(k,t) for k,t in lines.items()))
asyncio.run(main())
