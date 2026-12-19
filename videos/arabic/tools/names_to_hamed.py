"""Render the name forms with Brian, then convert each into Hamed's voice in one model load."""
import sys, types, os, asyncio, subprocess
sys.path.insert(0, "OpenVoice")
t = types.ModuleType("openvoice.text"); t.text_to_sequence = lambda *a, **k: []; sys.modules["openvoice.text"] = t
w = types.ModuleType("wavmark"); w.load_model = lambda: types.SimpleNamespace(to=lambda d: None); sys.modules["wavmark"] = w
import torch; torch.set_num_threads(4)
if not hasattr(torch.jit, "script"): torch.jit.script = lambda f: f
from openvoice.api import ToneColorConverter
FORMS = {"dovy": "Dovy", "dovy ui": "Dovy UI", "dovy db": "Dovy DB", "dovy cache": "Dovy Cache", "dovy stream": "Dovy Stream", "dovy cc": "dovy dot C C"}
os.makedirs("names", exist_ok=True)
tts = "/private/tmp/claude-501/s/710323530167/scratchpad/tts/venv/bin/python"
for k, say in FORMS.items():
    code = f"""
import asyncio, edge_tts, subprocess
async def m():
    b=b"".join([c["data"] async for c in edge_tts.Communicate({say!r}, "en-US-BrianMultilingualNeural", pitch="-4Hz").stream() if c["type"]=="audio"])
    subprocess.run(["ffmpeg","-v","error","-y","-i","pipe:0","-ar","22050","-ac","1","names/src_{k.replace(' ','_')}.wav"],input=b,check=True)
asyncio.run(m())"""
    subprocess.run([tts, "-c", code], check=True)
c = ToneColorConverter("conv/config.json", device="cpu"); c.load_ckpt("conv/checkpoint.pth")
src, tgt = torch.load("se_src.pt"), torch.load("se_tgt.pt")
tau = float(sys.argv[1]) if len(sys.argv) > 1 else 0.3
for k in FORMS:
    n = k.replace(" ", "_")
    c.convert(f"names/src_{n}.wav", src, tgt, output_path=f"names/{n}.wav", tau=tau)
print("ok")
