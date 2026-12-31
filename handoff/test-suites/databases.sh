# databases.sh : the packages of Dovy-DB one by one, then Dovy-Cache; stream2.sh tests Dovy-Stream
export DOVY_RUNTIME_TARGETS=wasm32-unknown-unknown,wasm32-wasip2 CI=1 DOVY_VERIFY_MIR=0 NO_COLOR=1
W=/home/user/ter; O=/home/user/logs/packages; mkdir -p $O; cd /home/user; T="timeout 1800 python3 /home/user/runner/tst.py $W $O"
for p in $(ls -d $W/db/*/dovy.toml | sed 's/.*db\///; s/\/dovy.toml//'); do $T db_$p db/$p; done; $T cache . --group cache; echo DATABASES DONE
