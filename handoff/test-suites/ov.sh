# ov.sh WT CMD... : CMD in an overlay of WT
D=$(mktemp -d /tmp/oneXXXX); W=$1; shift; unshare -m sh -c 'mkdir $0/u $0/w $0/t; W=$1; shift; mount -t overlay overlay -o lowerdir=$W,upperdir=$0/u,workdir=$0/w $W && cd $W && TMPDIR=$0/t exec "$@"' $D $W "$@"; r=$?; rm -r $D; exit $r
