/root/v/env/bin/python music.py . music.wav && /root/v/env/bin/python mix.py . music.wav mix0.wav && ffmpeg -v error -y -i mix0.wav -af "alimiter=limit=0.68:attack=4:release=60:level=disabled" -ar 48000 mix.wav
python3 subs.py && cp Dovy-Flow.srt Dovy-Flow-normal.srt
