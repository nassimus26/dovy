# Arabic versions of the Dovy videos

Not published on dovy.cc for now.

| File | Length |
|---|---|
| `presentation-ar.mp4` | 8 min 51 s (desktop) |
| `presentation-mobile-ar.mp4` | 3 min 48 s (mobile) |

The narration is in Arabic and keeps the technical terms in English. On-screen text stays in English.
`*-ar.srt` are the Arabic subtitles.

- The voice is Microsoft `ar-SA-HamedNeural` (edge-tts), a native Arabic voice, English terms included.
  No Arabic voice says "Dovy" (they all say "Duffy"), so `tools/ar_hamed.py` cuts in only that word
  (and Dovy-UI, Dovy-DB, dovy.cc...) from `en-US-BrianMultilingualNeural`, pitched toward Hamed and matched in
  loudness. Brian voicing whole lines was tried and dropped: he guesses the language and slipped into Hebrew.
- The lines are in `presentation.ar.json` and `presentation-mobile.ar.json`, keyed by the cue number of the
  English subtitles. Commands are written as "يمكنك …" ("you can …"), and tests are "automated tests".
- `tools/ar_tts.py` voices whole lines with one voice (used for comparison).
- `tools/build_ar.py` builds a video:
  - Each Arabic line starts where the English line did.
  - Where a line needs more room, the frame is held.
  - The music is the video's own, separated from the English voice with Demucs (`htdemucs --two-stems vocals`)
    and lengthened during the holds.
