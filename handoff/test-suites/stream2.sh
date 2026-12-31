# stream.sh WORKTREE LOGS : the Dovy-Stream tests with librdkafka 2.3 (the system's), then with 2.16, then the real clients
W=$1; O=$2; mkdir -p $O; T="timeout 1500 python3 /home/user/runner/tst.py $W $O"
$T stream_rdk23 . --group stream
R=/home/user/rdk216/lib; LD_LIBRARY_PATH=$R LIBRARY_PATH=$R PKG_CONFIG_PATH=$R/pkgconfig C_INCLUDE_PATH=${R%lib}include $T stream_rdk216 . --group stream
