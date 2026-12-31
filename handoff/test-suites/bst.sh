# bs.sh OUT [PATCH-TO-REVERSE] [flags] : dovydb_stress from the worktree, built on a throwaway copy
D=$(mktemp -d /tmp/bsXXXX); O=$1; R=$2; F=$3
unshare -m sh -c 'mkdir $0/u $0/w && mount -t overlay overlay -o lowerdir=/home/user/ter,upperdir=$0/u,workdir=$0/w /home/user/ter && cd /home/user/ter && { [ -z "$2" ] || patch -s -R -p1 < $2; } && DOVY_VERIFY_MIR=0 NO_COLOR=1 target/release/dovy build db/stress $3 -o $1' $D $O "$R" "$F" > $O.log 2>&1; echo "$O rc $? $D"
