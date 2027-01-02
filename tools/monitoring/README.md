# Monitoring a Dovy program

A program serves its metrics in the Prometheus format with
`Server(metrics = true)`, at `/metrics`, or renders them itself with
`metrics.runtime()` and `metrics.render()`. The runtime's own counters come
under Prometheus' standard `process_*` names and `dovy_*` names (spec 20.10,
24.8).

- `dovy-runtime-dashboard.json`: a Grafana dashboard (Dashboards, New,
  Import) over those names: CPU and memory, allocations by block size,
  memory budgets, the cycle collector, fibers, run queues, switches, steals,
  blocking calls, lock waits and I/O. Pick the Prometheus data source, the
  job and the instances at the top.
- `dovy-runtime-alerts.yml`: Prometheus alert rules for collector pauses,
  a growing heap, full or refusing memory budgets, backlogged run queues,
  blocking calls waiting for an I/O thread, lock contention, open files and
  restarts.
- `check.sh`: loads both into a real Grafana and Prometheus that read a Dovy
  program, asks every query of every panel, and sends the program's metrics
  and profiles to a real OpenTelemetry collector. It needs Linux and docker.
