# Arabic versions of the Dovy videos

Not published on dovy.cc for now.

| File | Length |
|---|---|
| `presentation-ar.mp4` | 9 min 17 s (desktop) |
| `presentation-mobile-ar.mp4` | 4 min 1 s (mobile) |

The narration is in Arabic and keeps the technical terms in English. On-screen text stays in English.
`*-ar.srt` are the Arabic subtitles.

- One voice only: Microsoft `ar-SA-HamedNeural` (edge-tts), a native Arabic voice, English terms included.
  Hamed has no "v" sound, so he says the name close to "Doffy". Cutting in "Dovy" from another voice (even
  converted into his) was tried and dropped, as was Brian (multilingual) for whole lines: he slipped into Hebrew.
- The lines are in `presentation.ar.json` and `presentation-mobile.ar.json`, keyed by the cue number of the
  English subtitles. Commands are written as "يمكنك …" ("you can …"), and tests are "automated tests", and "readable code" is "كودٌ سهلُ القراءة".
- `tools/ar_tts.py` voices the lines: `VOICE=ar-SA-HamedNeural python ar_tts.py lines.json outDir`. It respells "differentiation" for the voice.
- `tools/build_ar.py` builds a video:
  - Each Arabic line starts where the English line did.
  - Where a line needs more room, the frame is held.
  - The music is the video's own, separated from the English voice with Demucs (`htdemucs --two-stems vocals`)
    and lengthened during the holds.

Monitoring scene (20 Dec 2026): cut in by hand rather than rebuilt, after "No VM. Instant start." (desktop
6:52.267, 27.6 s; mobile 3:03.133, 13.1 s). The frames are the English scene's (`../narration/scenes/monitor.swift`,
with its last argument stretching the moments inside the first line: 1.12 desktop, 1.35 mobile), voiced by Hamed.
The line files are renumbered to the English cues: desktop 51–54, mobile 32–33.
