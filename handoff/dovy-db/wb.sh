# wb.sh NAME: wait for the build
for i in $(seq 1 190); do [ -f /tmp/w/b-$1.txt ] && break; sleep 3; done; tail -1 /tmp/w/build-$1.txt; ls /tmp/w/bin/$1
