#!/bin/sh
# run.sh DOVY: records the program, then looks for the password.
cd "$(dirname "$0")" || exit 2
echo 'APP_DB_PASSWORD=hunter-two' > .env
DOVY_PROFILE=dev "$1" run --record t.dovytrace t.dovy
if grep -a -q hunter-two t.dovytrace; then echo "the recording holds the password"; else echo "clean"; fi
rm -f .env t.dovytrace t.dovytrace.key
