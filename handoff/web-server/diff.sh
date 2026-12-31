cd /home/user/bw; PORT=18301 ./$1 & a=$!; PORT=18302 ./$2 & b=$!; sleep 1; q=()
for s in 1 2 3; do timeout 60 python3 diff.py 18301 18302 ${3:-3000} $s > /tmp/df$s & q+=($!); done; wait ${q[@]}; kill $a $b
for s in 1 2 3; do tail -4 /tmp/df$s | cut -c1-1200; done
