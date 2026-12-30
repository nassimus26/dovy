# Dovy-Flow and Apache Airflow

30 December 2026, Linux x64, one machine with 4 processor cores and 15 GB. Dovy-Flow is a release build. Airflow is 3.4.1 with its `LocalExecutor` and `parallelism = 32`. Both kept their runs in the same PostgreSQL 16 server.

The steps do almost nothing (they add 1), so the figures show what the tool itself costs, from the start of a run to its end.

| Flow | Airflow 3.4.1, 2 runs | Dovy-Flow, 3 runs |
|---|---|---|
| 20 steps, one after the other | 26.5 s, 20.4 s | 0.05 s, 0.07 s, 0.05 s |
| 1 step, then 200 side by side, then 1 | 32.7 s, 38.3 s | 0.20 s, 0.21 s, 0.27 s |
| 1 step, then 5,000 items of a list, then 1 | not measured | 6.5 s, 6.9 s, 7.0 s |

**How to read them.** Airflow starts a Python process for each task, which keeps tasks apart from each other and takes most of its time here. Dovy-Flow runs its steps as tasks inside one program. When a step works for minutes, the difference is small. It counts for flows of many short steps.

**What was not tried:** several machines, Airflow's other executors, and settings made for speed.

## The programs

Airflow:

```python
@task
def first(): return 1
@task
def more(x): return x + 1
@task
def last(xs): return sum(xs)

@dag(schedule=None, start_date=datetime(2026, 1, 1), catchup=False)
def chain():
    x = first()
    for _ in range(19):
        x = more(x)

@dag(schedule=None, start_date=datetime(2026, 1, 1), catchup=False)
def wide():
    a = first()
    last([more.override(task_id=f"t{i}")(a) for i in range(200)])
```

Dovy-Flow:

```dovy
import dovyflow.{Flow, Flows, Upstream, Step}
import postgres
import postgres.{Config}

fun chain(): Flow {
    let f = Flow("chain")
    var x = f.step("first") { _ -> Ok(1) }
    for i in 1..19 {
        let before = x
        x = f.step("more$i", after = [before]) { run -> Ok(run.result(before) + 1) }
    }
    return f
}

fun wide(): Flow {
    let f = Flow("wide")
    let a = f.step("first") { _ -> Ok(1) }
    let all = List.generate(200) { i -> f.step("t$i", after = [a]) { run -> Ok(run.result(a) + 1) } }
    f.step("last", after = f.steps) { run -> Ok(all.map({ run.result(it) }).sum()) }
    return f
}

fun many(): Flow {
    let f = Flow("many")
    let a = f.step("first") { _ -> Ok(List.generate(5000) { i -> i }) }
    let b = f.each<Int, Int>("each", a) { _, x -> Ok(x + 1) }
    f.step("last", after = [b]) { run -> Ok(run.result(b).sum()) }
    return f
}

fun main(args: List<String>): Result<Unit> {
    let pool = postgres.Pool(Config.url(args[0])?)
    let (c, w, m) = (chain(), wide(), many())
    let flows = Flows(pool.database(), [c, w, m], concurrency = 32)
    for f in [c, w, m] {
        for _ in 1..3 {
            let id = flows.start(f, 0)?
            flows.finish(id, most = 60s)?
            let r = flows.info(id)? ?? fail("no run")
            print("${f.name}: ${r.state} ${((r.ended ?? r.at).nanos - (r.started ?? r.at).nanos) / 1000000} ms")
        }
    }
    return Ok(Unit)
}
```
