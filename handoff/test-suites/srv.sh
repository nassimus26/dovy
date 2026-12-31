# srv.sh WORKTREE LOGS : the driver tests on real servers
W=$1; O=$2; b() { ls $W/target/release/build/dovy_cli/*/out/$1-???????????????? | head -1; }
psql -q postgres://t:t@127.0.0.1:55432/t -c "create database u" 2>/dev/null
PG=postgres://t:t@127.0.0.1:55432; MY='mysql://t:t@127.0.0.1:53306/t?ssl-mode=disabled&get-server-public-key=true'; MA='mysql://t:t@127.0.0.1:53307/t?ssl-mode=disabled'
A="sh /home/user/runner/allof.sh $W"
(DOVY_POSTGRES_URL=$PG/t DOVY_POSTGRES_MD5_URL=postgres://t:secret@127.0.0.1:55433/t $A $(b postgres) all $O/srv_postgres.log) &
(DOVY_MONGO_URL=mongodb://127.0.0.1:57017/dovy DOVY_MONGO_AUTH_URL=mongodb://t:secret@127.0.0.1:57018/dovy $A $(b mongo) all $O/srv_mongo.log) &
(DOVY_POSTGRES_URL=$PG/u DOVY_MYSQL_URL=$MY $A $(b db_url) all $O/srv_dburl_my.log; DOVY_POSTGRES_URL=$PG/u DOVY_MYSQL_URL=$MA $A $(b db_url) all $O/srv_dburl_ma.log) &
D=$(mktemp -d /tmp/oneXXXX); (KAFKA_BOOTSTRAP=127.0.0.1:59092 DOVY_VERIFY_MIR=0 NO_COLOR=1 unshare -m sh -c 'mkdir $0/u $0/w && mount -t overlay overlay -o lowerdir=$1,upperdir=$0/u,workdir=$0/w $1 && cd $1/packages/kafka && exec $1/target/release/dovy test' $D $W > $O/srv_kafka.log 2>&1; echo "kafka rc $?"; grep "test result" $O/srv_kafka.log) &
wait; echo "said not set:"; grep -l "is not set\|not set:" $O/srv_*.log
B=$(b models_sql); A1="sh /home/user/runner/one.sh $W $B"
DOVY_POSTGRES_URL=$PG/t $A1 the_packages_keep_their_data_in_postgresql $O/srv_models_pg.log
DOVY_MYSQL_URL=$MY $A1 the_packages_keep_their_data_in_mysql $O/srv_models_my.log
DOVY_MYSQL_URL=$MA $A1 the_packages_keep_their_data_in_mysql $O/srv_models_ma.log
$A1 the_packages_keep_their_data_in_sqlite $O/srv_models_lite.log
echo "said not set:"; grep -l "is not set" $O/srv_*.log
