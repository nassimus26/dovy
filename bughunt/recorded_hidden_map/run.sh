#!/bin/sh
# run.sh DOVY: records the program, then looks for the three secrets.
cd "$(dirname "$0")" || exit 2
ONE=secret-one TWO=secret-two THREE=secret-three "$1" run --record t.dovytrace t.dovy
for s in secret-one secret-two secret-three; do
    if grep -a -q "$s" t.dovytrace; then echo "the recording holds $s"; else echo "$s: clean"; fi
done
rm -f t.dovytrace t.dovytrace.key
