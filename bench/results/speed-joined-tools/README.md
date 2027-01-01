# How `SPEED-JOINED.md` was measured

The scripts of the measuring session of lane 13, as they ran on its machine (paths under `/opt/m`, compilers in `/opt/c`, a worktree of the measured tip in `/opt/w/new`). They are kept to show the method; they are not part of the benchmarks.

- `run3.sh`, `run5.sh`, `tip.sh`: the calls of `bench/compare.py` (nine rounds, 31 for `mapreduce`, 41 for repeats; a new tip).
- `ir.py`: instruction counts with callgrind for the binaries `compare.py` left. `irone.py`: the same for one compiler, used at each join.
- `codediff.py`: which functions of a program differ between two builds, addresses taken out. Build both from the same directory: the path of the source, as given to the compiler, is in the code.
- `report.py`, `compose.py`: the JSON, the tables and the two pages. `paired.py`: ratios in pairs of the same round, best runs. `steps.py`: instructions after each join.
- `build_at.sh`: the compiler at one commit. `hourly.sh`: step 7, a new tip of `speed-joined`.
- `lz4/`: the LZ4 decoder of `stream/broker/src/codecs.dovy` as a program, with the source of 0.5.7 and with lane 6's; `alt.py` timed them in turn (`times.json`).
