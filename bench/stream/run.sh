#!/bin/bash
# Dovy-Stream against Apache Kafka, measured by Kafka's own perf tools
# (kafka-producer-perf-test.sh, kafka-consumer-perf-test.sh) from the
# Kafka release being compared. Run one system at a time on the same
# machine; nothing else runs meanwhile.
#
#   run.sh NAME BOOTSTRAP REPLICAS   -> raw/NAME-*.txt
#
# NAME is a label (kafka-1, dovy-1, dovy-1-nosync, kafka-3, dovy-3),
# BOOTSTRAP the brokers, REPLICAS the topics' replication factor. Each
# case runs three times on a new topic of 8 partitions; chart.py takes the
# median. Cases:
#   p100-all   produce 2,000,000 records of 100 B, acks=all
#   p1k-all    produce 500,000 records of 1 KiB, acks=all
#   p100-one   produce 2,000,000 records of 100 B, acks=1
#   c100       consume the 2,000,000 records of p100-all
#   lat        produce 1 KiB records at 5,000/s for 30 s, acks=all:
#              latency percentiles
set -e
K=${KAFKA_BIN:?set KAFKA_BIN to the Kafka release bin directory}
NAME=$1
BOOT=$2
RF=$3
OUT=$(dirname "$0")/raw
mkdir -p "$OUT"
props="bootstrap.servers=$BOOT linger.ms=5 batch.size=65536"
topic() {
  $K/kafka-topics.sh --bootstrap-server "$BOOT" --create --topic "$1" --partitions 8 --replication-factor "$RF" > /dev/null
}
for run in 1 2 3; do
  t=bench-$NAME-$run-$RANDOM
  topic $t
  $K/kafka-producer-perf-test.sh --topic $t --num-records 2000000 --record-size 100 --throughput -1 \
    --producer-props $props acks=all 2>&1 | tail -1 > "$OUT/$NAME-p100-all-$run.txt"
  $K/kafka-consumer-perf-test.sh --bootstrap-server "$BOOT" --topic $t --messages 2000000 --timeout 60000 \
    2>&1 | tail -1 > "$OUT/$NAME-c100-$run.txt"
  t2=bench-$NAME-1k-$run-$RANDOM
  topic $t2
  $K/kafka-producer-perf-test.sh --topic $t2 --num-records 500000 --record-size 1024 --throughput -1 \
    --producer-props $props acks=all 2>&1 | tail -1 > "$OUT/$NAME-p1k-all-$run.txt"
  t3=bench-$NAME-one-$run-$RANDOM
  topic $t3
  $K/kafka-producer-perf-test.sh --topic $t3 --num-records 2000000 --record-size 100 --throughput -1 \
    --producer-props $props acks=1 2>&1 | tail -1 > "$OUT/$NAME-p100-one-$run.txt"
  t4=bench-$NAME-lat-$run-$RANDOM
  topic $t4
  $K/kafka-producer-perf-test.sh --topic $t4 --num-records 150000 --record-size 1024 --throughput 5000 \
    --producer-props bootstrap.servers=$BOOT linger.ms=0 acks=all 2>&1 | tail -1 > "$OUT/$NAME-lat-$run.txt"
  for f in p100-all c100 p1k-all p100-one lat; do echo "$NAME $f $run: $(cat $OUT/$NAME-$f-$run.txt)"; done
done
