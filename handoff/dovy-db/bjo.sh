#!/bin/bash
# bjo.sh NAME: release server of w57 as /tmp/w/bin/NAME, in the background
rm -f /tmp/w/b-$1.txt; cd /tmp/w/w57/db/node; nohup setsid bash -c "/tmp/w/bin/${T:-dovy-own} build --release > /tmp/w/build-$1.txt 2>&1 && cp target/release/dovy_db /tmp/w/bin/$1; echo done > /tmp/w/b-$1.txt" >/dev/null 2>&1 &
