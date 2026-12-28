#!/bin/sh
# run.sh COMPILER: records the program, then looks for the password.
cd "$(dirname "$0")" || exit 2
"$1" run --record t.dovytrace t.dovy -- --login.password=hunter-two
if grep -a -q hunter-two t.dovytrace; then echo "the recording holds the password"; else echo "clean"; fi
rm -f t.dovytrace t.dovytrace.key
