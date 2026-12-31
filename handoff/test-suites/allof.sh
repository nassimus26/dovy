# one.sh WORKTREE BINARY TEST LOG : one test on an overlay of its own
W=$1; B=$2; N=$3; O=$4; D=$(mktemp -d /tmp/oneXXXX)
export DOVY_VERIFY_MIR=${VER:-0} DOVY_CONFORMANCE=required NO_COLOR=1 PATH=/home/user/runner/bin:$PATH CARGO_MANIFEST_DIR=$W/crates/dovy_cli
unshare -m sh -c 'mkdir $0/u $0/w $0/t && mount -t overlay overlay -o lowerdir=$1,upperdir=$0/u,workdir=$0/w $1 && cd $1/crates/dovy_cli && TMPDIR=$0/t exec "$2" --nocapture --test-threads=1' $D $W $B $N > $O 2>&1
echo "$N rc $?"; tail -2 $O
