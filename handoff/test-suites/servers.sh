# servers.sh start|stop : PostgreSQL (55432, MD5 55433), MySQL 53306, MariaDB 53307, MongoDB replica set 57017 and with a user 57018, Kafka 59092
S=/tmp/srv; P=$(ls -d /usr/lib/postgresql/*/bin | tail -1); M=/tmp/mysql8/x
pg() { runuser -u postgres -- $P/pg_ctl "$@" | tail -1; }
if [ "$1" = stop ]; then
  pg -D $S/pg/d stop; pg -D $S/pg/m stop; kill $(cat $S/my/pid $S/ma/pid $S/m1.pid $S/m2.pid $S/k.pid) 2>/dev/null; exit 0; fi
[ -d $S/pg/m ] || { echo secret > $S/pw; chmod 644 $S/pw; runuser -u postgres -- $P/initdb -D $S/pg/m -A md5 -U t --pwfile=$S/pw -E UTF8 >/dev/null 2>&1; sed -i 's/^#*password_encryption.*/password_encryption = md5/' $S/pg/m/postgresql.conf; }
pg -D $S/pg/d -o "-p 55432 -k $S/pg" -l $S/pg/log -w start; pg -D $S/pg/m -o "-p 55433 -k $S/pg" -l $S/pg/logm -w start
sd() { setsid "$@" < /dev/null; }
sd $M/usr/sbin/mysqld --no-defaults --user=mysql --secure-file-priv=NULL --datadir=$S/my/d --port=53306 --bind-address=127.0.0.1 --socket=$S/my/s --mysqlx=OFF --pid-file=$S/my/pid --lc-messages-dir=$M/usr/share/mysql --character-sets-dir=$M/usr/share/mysql/charsets --init-file=$S/init.sql > $S/my.log 2>&1 &
sd mariadbd --no-defaults --user=mysql --datadir=$S/ma/d --port=53307 --bind-address=127.0.0.1 --socket=$S/ma/s --pid-file=$S/ma/pid --init-file=$S/init.sql > $S/ma.log 2>&1 &
mkdir -p $S/m1 $S/m2
sd $S/mongo/bin/mongod --dbpath $S/m1 --port 57017 --bind_ip 127.0.0.1 --replSet r --wiredTigerCacheSizeGB 0.3 --pidfilepath $S/m1.pid > $S/m1.log 2>&1 &
sd $S/mongo/bin/mongod --dbpath $S/m2 --port 57018 --bind_ip 127.0.0.1 --auth --wiredTigerCacheSizeGB 0.3 --pidfilepath $S/m2.pid > $S/m2.log 2>&1 &
K=$S/kafka
if [ ! -d $S/kd ]; then
  sed -e "s#^listeners=.*#listeners=PLAINTEXT://127.0.0.1:59092,CONTROLLER://127.0.0.1:59093#; s#^advertised.listeners=.*#advertised.listeners=PLAINTEXT://127.0.0.1:59092#; s#^controller.quorum.voters=.*#controller.quorum.voters=1@127.0.0.1:59093#; s#^controller.quorum.bootstrap.servers=.*#controller.quorum.bootstrap.servers=127.0.0.1:59093#; s#^log.dirs=.*#log.dirs=$S/kd#" $K/config/kraft/server.properties > $S/k.properties
  $K/bin/kafka-storage.sh format --standalone -t $($K/bin/kafka-storage.sh random-uuid 2>/dev/null) -c $S/k.properties > $S/kf.log 2>&1 || $K/bin/kafka-storage.sh format -t $($K/bin/kafka-storage.sh random-uuid 2>/dev/null) -c $S/k.properties >> $S/kf.log 2>&1
fi
KAFKA_HEAP_OPTS="-Xmx512m" sd $K/bin/kafka-server-start.sh $S/k.properties > $S/k.log 2>&1 & echo $! > $S/k.pid
sleep 12
$S/v/bin/python - <<'Y'
import pymongo
c=pymongo.MongoClient('mongodb://127.0.0.1:57017/?directConnection=true')
try: c.admin.command('replSetInitiate',{'_id':'r','members':[{'_id':0,'host':'127.0.0.1:57017'}]})
except Exception as e: print(str(e)[:80])
c=pymongo.MongoClient('mongodb://127.0.0.1:57018/?directConnection=true')
try: c.admin.command('createUser','t',pwd='secret',roles=['root']); 
except Exception as e: print(str(e)[:80])
a=pymongo.MongoClient('mongodb://t:secret@127.0.0.1:57018/')
try: a.dovy.command('createUser','t',pwd='secret',roles=['readWrite'])
except Exception as e: print(str(e)[:80])
Y
grep -c "Kafka Server started" $S/k.log; grep -h "ready for conn" $S/my.log $S/ma.log | cut -c1-90; ss -ltn | grep -oE "127.0.0.1:5[0-9]{4}" | sort -u | tr '\n' ' '
