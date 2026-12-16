#!/bin/bash
# Start Apache Kafka in KRaft mode for run.sh: `kafka.sh 1` one combined
# broker+controller on 127.0.0.1:9201, `kafka.sh 3` three of them on
# 9201-9203 (controllers on 9301-9303), data in /tmp/kbench. Each JVM gets
# a 1 GiB heap. `kafka.sh stop` stops them. Default settings otherwise:
# like Kafka's, the log is not synced before an acknowledgement.
set -e
K=${KAFKA_BIN:?set KAFKA_BIN to the Kafka release bin directory}
if [ "$1" = stop ]; then
  pkill -f "kafka.Kafka /tmp/kbench" || true
  exit 0
fi
N=$1
rm -rf /tmp/kbench && mkdir -p /tmp/kbench
voters=""
for i in $(seq 1 $N); do voters="$voters${voters:+,}$i@127.0.0.1:930$i"; done
cluster=$($K/kafka-storage.sh random-uuid)
rf=$(( N < 3 ? N : 3 ))
for i in $(seq 1 $N); do
  cat > /tmp/kbench/s$i.properties <<P
process.roles=broker,controller
node.id=$i
controller.quorum.voters=$voters
listeners=PLAINTEXT://127.0.0.1:920$i,CONTROLLER://127.0.0.1:930$i
advertised.listeners=PLAINTEXT://127.0.0.1:920$i
inter.broker.listener.name=PLAINTEXT
controller.listener.names=CONTROLLER
listener.security.protocol.map=CONTROLLER:PLAINTEXT,PLAINTEXT:PLAINTEXT
log.dirs=/tmp/kbench/d$i
offsets.topic.replication.factor=$rf
transaction.state.log.replication.factor=$rf
transaction.state.log.min.isr=1
share.coordinator.state.topic.replication.factor=$rf
group.initial.rebalance.delay.ms=0
P
  $K/kafka-storage.sh format -t $cluster -c /tmp/kbench/s$i.properties > /dev/null
  KAFKA_HEAP_OPTS="-Xms1g -Xmx1g" setsid $K/kafka-server-start.sh /tmp/kbench/s$i.properties > /tmp/kbench/n$i.log 2>&1 &
done
for i in $(seq 1 60); do
  $K/kafka-broker-api-versions.sh --bootstrap-server 127.0.0.1:9201 > /dev/null 2>&1 && break
  sleep 1
done
