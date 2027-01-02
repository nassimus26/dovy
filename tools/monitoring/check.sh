#!/usr/bin/env bash
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Loads the dashboard and the alert rules into a real Grafana and Prometheus,
# which read a Dovy program, and sends its traces, metrics and profiles to a
# real OpenTelemetry collector. Needs Linux, docker, curl, jq and `dovy`.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
cat > "$work/app.dovy" <<'DOVY'
import http.{Response, Router, Server}
import otel

fun hotLoop(n: Int): Int {
    var x = n
    for i in 0..<3000000 {
        x = (x * 1103515245 + 12345 + i) % 2147483647
    }
    return x
}

fun work() {
    var s = 0
    while s >= 0 {
        s = hotLoop(s % 7)
        sleep(5ms)
    }
}

fun main() {
    _ = otel.install("http://127.0.0.1:4318", serviceName = "checked", interval = 2s, profiles = true)
    async { work() }
    let router = Router().get("/") { _ -> Response.text("up") }
    _ = Server(host = "127.0.0.1", port = 8123, metrics = true).serve(router)
}
DOVY
cat > "$work/prometheus.yml" <<'YML'
global: {scrape_interval: 2s, evaluation_interval: 2s}
rule_files: [/rules/dovy-runtime-alerts.yml]
scrape_configs:
  - job_name: checked
    static_configs: [{targets: ["127.0.0.1:8123"]}]
YML
cat > "$work/collector.yml" <<'YML'
receivers: {otlp: {protocols: {http: {endpoint: "127.0.0.1:4318"}}}}
exporters: {debug: {verbosity: detailed}}
service:
  pipelines:
    metrics: {receivers: [otlp], exporters: [debug]}
    traces: {receivers: [otlp], exporters: [debug]}
    profiles: {receivers: [otlp], exporters: [debug]}
YML
chmod -R a+rX "$work"
dovy build "$work/app.dovy" -o "$work/app"
app=
stop() {
  [ -z "$app" ] || kill "$app" 2>/dev/null || true
  docker rm -f dovy-check-prometheus dovy-check-grafana dovy-check-collector >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap stop EXIT
docker run -d --name dovy-check-collector --network host -v "$work/collector.yml:/c.yml:ro" \
  otel/opentelemetry-collector-contrib:latest --config /c.yml --feature-gates=service.profilesSupport >/dev/null
docker run --rm -v "$here:/rules:ro" --entrypoint promtool prom/prometheus:latest check rules /rules/dovy-runtime-alerts.yml
docker run -d --name dovy-check-prometheus --network host -v "$here:/rules:ro" -v "$work/prometheus.yml:/etc/prometheus/prometheus.yml:ro" prom/prometheus:latest >/dev/null
docker run -d --name dovy-check-grafana --network host grafana/grafana:latest >/dev/null
# Asks again until `command` holds, two minutes at most.
until_ok() {
  for _ in $(seq 60); do if "$@" >/dev/null 2>&1; then return 0; fi; sleep 2; done
  echo "never held: $*" >&2
  return 1
}
until_ok curl -sf http://127.0.0.1:3000/api/health
"$work/app" & app=$!
asks() { curl -sf -G http://127.0.0.1:9090/api/v1/query --data-urlencode "query=$1" | jq -e '.data.result | length > 0'; }
until_ok asks 'rate(process_cpu_seconds_total{job="checked"}[20s]) > 0'
rules=$(curl -sf http://127.0.0.1:9090/api/v1/rules)
echo "$rules" | jq -e '[.data.groups[].rules[] | select(.lastError != null and .lastError != "")] | length == 0' >/dev/null
echo "prometheus: $(echo "$rules" | jq '[.data.groups[].rules[]] | length') rules loaded, no error"

grafana=http://admin:admin@127.0.0.1:3000/api
source=$(curl -sf -H 'Content-Type: application/json' "$grafana/datasources" -d '{"name":"p","type":"prometheus","access":"proxy","url":"http://127.0.0.1:9090"}' | jq -r .datasource.uid)
jq '{dashboard: (. + {id: null}), overwrite: true}' "$here/dovy-runtime-dashboard.json" |
  curl -sf -H 'Content-Type: application/json' "$grafana/dashboards/db" -d @- | jq -e '.status == "success"' >/dev/null
# Each query of each panel, through Grafana as the panel asks it.
failed=0 asked=0 filled=0
while IFS= read -r expr; do
  expr=${expr//\$job/checked}; expr=${expr//\$instance/.*}; expr=${expr//\$\{job\}/checked}; expr=${expr//\$\{instance\}/.*}
  expr=${expr//\$__rate_interval/20s}
  answer=$(jq -n --arg e "$expr" --arg u "$source" '{from:"now-5m",to:"now",queries:[{refId:"A",expr:$e,datasource:{uid:$u},intervalMs:1000,maxDataPoints:100}]}' |
    curl -s -H 'Content-Type: application/json' "$grafana/ds/query" -d @-)
  asked=$((asked + 1))
  if [ "$(echo "$answer" | jq -r '.results.A.error // .message // ""')" != "" ]; then
    echo "panel query failed: $expr: $answer" >&2; failed=1
  elif echo "$answer" | jq -e '[.results.A.frames[]?.data.values[]?[]?] | length > 0' >/dev/null; then
    filled=$((filled + 1))
  else
    echo "no data: $expr"
  fi
done < <(curl -sf "$grafana/dashboards/uid/dovy-runtime" | jq -r '.dashboard.panels[] | .targets[]?.expr')
echo "grafana: $asked panel queries, $filled with data"
[ "$failed" = 0 ] && [ "$filled" -gt $((asked / 2)) ]

# The whole log is read: with `-q`, grep ends first, and `docker` fails.
seen() { docker logs dovy-check-collector 2>&1 | grep -c "$1"; }
until_ok seen hotLoop || { docker logs dovy-check-collector 2>&1 | tail -60; exit 1; }
until_ok seen dovy_build_info
echo "collector: metrics and a profile that names the busy function"
