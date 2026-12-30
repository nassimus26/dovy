# The Dovy-Flow video

Made like the Dovy-DB and Dovy-Broker videos (see `../db/README.md` for the tools), 19 scenes. The version (30 December 2026) is built around the flow editor.

1. `python make_flow.py MODELS WORK` records the voice and writes `timing.js`.
2. `sh look.sh SCENE 25 50 75 97` shows four stills of a scene.
3. `sh filmall.sh` films every scene, `sh sound.sh` makes the music, the mix and the subtitles.
4. `sh join.sh` puts the frames together; `sh fast.sh 24` writes the final file, 1.6% faster.

The scenes `meet`, `draw`, `kinds`, `try`, `both`, `script`, `air` and `back` show recordings of the real editor: `rec/PART/NNNN.jpg`,
one picture per moment (1600 x 900, 1.5 times the size), with the pointer's place in a list beside them. The pictures (about 100 MB) are not
in the repository; `recjs.py` turned their lists into `rec.js`. `rec()` in `tail.js` shows a moment in a window, moves the camera and draws the pointer.

`scenes.js` is put together by `python3 assemble.py` from `head.js`, `body1.js`, `new.js`, `body2.js`, `body3.js` and `tail.js`.

`ui/` holds the pictures of the real pages (1600 x 900, twice the size).

`DEV = true` in `kit.js` shows an "in development" mark in every scene; the owner had it taken out on 30 December 2026.
