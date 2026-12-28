#!/bin/sh
# run.sh COMPILER: gives the old key as an option, then as a variable.
cd "$(dirname "$0")" || exit 2
"$1" build t.dovy -o t.out || exit 1
./t.out --pool.max-idle=7
APP_POOL_MAX_IDLE=7 ./t.out
APP_POOL_MIN_IDLE=7 ./t.out
rm -f t.out
