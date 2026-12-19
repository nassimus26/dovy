# Arabic versions of the Dovy videos

Not published on dovy.cc for now.

| File | Length |
|---|---|
| `presentation-ar.mp4` | 8 min 36 s (desktop) |
| `presentation-mobile-ar.mp4` | 3 min 44 s (mobile) |

The narration is in Arabic and keeps the technical terms in English. On-screen text stays in English.
`*-ar.srt` are the Arabic subtitles.

- The voice is Microsoft `en-US-BrianMultilingualNeural` (edge-tts) speaking Arabic. It was chosen because
  no Arabic voice pronounces "Dovy" (they all say "Duffy").
- The lines are in `presentation.ar.json` and `presentation-mobile.ar.json`, keyed by the cue number of the
  English subtitles. Commands are written as "يمكنك …" ("you can …"), and tests are "automated tests".
- `tools/ar_split.py` voices each line clause by clause. Brian guesses the language of each request, and given a
  whole line he sometimes read Arabic as Hebrew. Each line was then checked with a speech recognizer (no window
  heard as Hebrew), and lines that still failed were reworded. It also respells "differentiation" for the voice.
- `tools/ar_tts.py` voices whole lines (the first approach).
- `tools/build_ar.py` builds a video:
  - Each Arabic line starts where the English line did.
  - Where a line needs more room, the frame is held.
  - The music is the video's own, separated from the English voice with Demucs (`htdemucs --two-stems vocals`)
    and lengthened during the holds.
