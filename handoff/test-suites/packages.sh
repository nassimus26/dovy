W=/home/user/ter; O=/home/user/logs/packages; cd /home/user; T="timeout 1200 python3 /home/user/runner/tst.py $W $O"
for p in $(cd $W; ls -d packages/*/ hosting/*/ ai/*/ ui/*/ 3d/ 3d/ui/ | sed 's/\/$//'); do [ -f $W/$p/dovy.toml ] && $T p_$(echo $p | tr / _) $p; done; $T db-drivers . --group db-drivers; echo PACKAGES DONE
