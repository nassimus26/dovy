# The Dovy-Flow video

Made like the Dovy-DB and Dovy-Broker videos (see `../db/README.md` for the tools), 16 scenes.

1. `python make_flow.py MODELS WORK` records the voice and writes `timing.js`.
2. `sh look.sh SCENE 25 50 75 97` shows four stills of a scene.
3. `sh filmall.sh` films every scene, `sh sound.sh` makes the music, the mix and the subtitles.
4. `sh join.sh` puts the frames together; `sh fast.sh 23` writes the final file, 0.8% faster.

`ui/` holds the pictures of the real pages (1600 x 900, twice the size).

`DEV = true` in `kit.js` shows an "in development" mark in every scene; the owner had it taken out on 30 December 2026.
