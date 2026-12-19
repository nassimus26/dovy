# Arabic versions of the Dovy videos

Not published on dovy.cc for now.

| File | Length |
|---|---|
| `presentation-ar.mp4` | 8 min 51 s (desktop) |
| `presentation-mobile-ar.mp4` | 3 min 48 s (mobile) |

The narration is in Arabic and keeps the technical terms in English. On-screen text stays in English.
`*-ar.srt` are the Arabic subtitles.

- The voice is Microsoft `ar-SA-HamedNeural` (edge-tts), a native Arabic voice, English terms included.
  No Arabic voice says "Dovy" (they all say "Duffy"), so the name (and Dovy-UI, Dovy-DB, dovy.cc...) is said by
  `en-US-BrianMultilingualNeural` and converted into Hamed's own voice with the OpenVoice V2 tone converter
  (`tools/names_to_hamed.py`), then cut in by `tools/ar_hamed.py`: one voice throughout.
- The lines are in `presentation.ar.json` and `presentation-mobile.ar.json`, keyed by the cue number of the
  English subtitles. Commands are written as "يمكنك …" ("you can …"), and tests are "automated tests".
- `tools/ar_tts.py` voices whole lines with one voice (used for comparison).
- `tools/build_ar.py` builds a video:
  - Each Arabic line starts where the English line did.
  - Where a line needs more room, the frame is held.
  - The music is the video's own, separated from the English voice with Demucs (`htdemucs --two-stems vocals`)
    and lengthened during the holds.
