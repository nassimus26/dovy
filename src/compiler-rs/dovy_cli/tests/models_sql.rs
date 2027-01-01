// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The packages that keep their data in the program's own SQL database
//! (`kv`, `vector`, `geo`, `graph`, `timeseries`, `outbox`, `batch`:
//! chapter 24) on real databases: SQLite always; PostgreSQL when
//! `DOVY_POSTGRES_URL` names one, MySQL or MariaDB when `DOVY_MYSQL_URL`
//! does (a local server with a certificate of its own making needs
//! `?ssl-mode=disabled&get-server-public-key=true`). Without those two
//! the tests say so and pass. The tables of these packages are dropped first:
//! name a database kept for tests.

use std::process::Command;

const PROGRAM: &str = r#"import sql
import sql.{Database, SqlValue}
import DRIVER
import kv
import vector
import geo
import geo.{Box, Places, Point}
import graph
import graph.{Direction, Graph}
import timeseries
import timeseries.{Aggregate, Sample, TimeSeries}
import time.{Instant}
import outbox
import batch

value Stop() : Error {
    pub get message: String = "stop"
}

fun connect(): Result<Database> = CONNECT

fun keys(db: Database): Result<Unit> {
    kv.prepare(db)?
    kv.prepare(db)?
    let s = kv.KeyValues<String>(db, "s")
    s.put("a", "1")?
    s.put("a", "é'\\ \"2\"")?
    s.put("A", "upper")?
    s.put("a ", "space")?
    print("get ${s.get("a")?} ${s.get("A")?} ${s.get("a ")?} ${s.get("none")?}")
    print("absent ${s.putIfAbsent("a", "x")?} ${s.putIfAbsent("b", "y")?}")
    print("cas ${s.compareAndSet("b", "no", "z")?} ${s.compareAndSet("b", "Y", "z")?} ${s.compareAndSet("b", "y", "z")?} ${s.compareAndSet("b", "z", "z")?}")
    for k in ["user:2", "user:1", "user:10", "User:1", "users", "useré"] {
        s.put(k, k)?
    }
    print("scan ${(s.scan("user:")?).map({ it.key })} ${(s.scan("user", after = "user:2")?).map({ it.key })}")
    s.put("short", "x", ttl = 50ms)?
    sleep(80ms)
    print("expired ${s.get("short")?} ${s.putIfAbsent("short", "new")?} ${s.get("short")?}")
    s.put("gone", "x", ttl = 1ms)?
    sleep(20ms)
    print("purge ${kv.purge(db)?} delete ${s.delete("A")?} ${s.delete("A")?}")
    // Inside a transaction, a key that is taken does not break it.
    let undone: Result<Unit> = db.transaction {
        s.putIfAbsent("a", "x")?
        s.put("in", "side")?
        Err(Stop())
    }
    db.transaction {
        print("taken ${s.putIfAbsent("a", "x")?}")
        s.put("kept", "yes")?
        Ok(Unit)
    }?
    print("undone ${undone.isErr()} ${s.get("in")?} ${s.get("kept")?}")
    // Many at once: one of them gives the key.
    var tasks = List<Task<Result<Int>>>()
    for n in 1..4 {
        tasks.add(async {
            let race = kv.KeyValues<Int>(connect()?, "race")
            var given = 0
            for i in 0..<20 {
                given += if race.putIfAbsent("k$i", n)? { 1 } else { 0 }
            }
            Ok(given)
        })
    }
    var won = 0
    for t in tasks {
        won += (await t)?
    }
    print("race $won")
    return Ok(Unit)
}

fun near(db: Database): Result<Unit> {
    vector.prepare(db)?
    for metric in [vector.Metric.L2, vector.Metric.Cosine, vector.Metric.Dot] {
        let v = vector.Vectors<String>(db, "$metric", 2, metric = metric)
        for (k, x, y) in [("a", 1.0, 0.0), ("b", 8.0, 6.0), ("c", 0.0, 2.0), ("d", -1.0, 0.0), ("a ", 3.0e-7, 4.0e-7)] {
            v.put(k, [x, y], "é $k")?
        }
        v.put("c", [0.0, 4.0], "new")?
        let hits = v.nearest([2.0, 0.0], 5)?
        print("$metric ${hits.map({ it.key })} ${hits.map({ (it.distance * 1000.0).round() })}")
        print("among ${(v.nearest([2.0, 0.0], 1, among = ["c", "d"])?).map({ it.item })} ${v.count()?} ${v.delete("a ")?} ${v.get("a")?}")
    }
    return Ok(Unit)
}

fun places(db: Database): Result<Unit> {
    geo.prepare(db)?
    geo.prepare(db)?
    let s = Places<String>(db, "s")
    s.put("paris", Point(0.0, 0.0), "wrong")?
    for (k, lat, lng) in [("paris", 48.8566, 2.3522), ("london", 51.5074, -0.1278), ("york", 40.7128, -74.006), ("fiji", -17.8, 178.0), ("samoa", -13.8, -172.1)] {
        s.put(k, Point(lat, lng), "é")?
    }
    let paris = Point(48.8566, 2.3522)
    let two = s.within(paris, 400000.0)?
    print("within ${two.map({ "${it.key} ${(it.distance / 1000.0).round()}" })} moved ${(s.within(Point(0.0, 0.0), 1000.0)?).count} nearest ${(s.nearest(paris, 3)?).map({ it.key })}")
    let there = s.get("paris")? ?? (Point(0.0, 0.0), "")
    print("box ${(s.inBox(Box(-20.0, 170.0, -10.0, -170.0))?).map({ it.key })} polygon ${(s.inPolygon([Point(48.0, 2.0), Point(50.0, 2.0), Point(48.0, 4.0)])?).map({ it.key })} get ${there.0.lat} ${there.0.lng} ${there.1}")
    return Ok(Unit)
}

fun links(db: Database): Result<Unit> {
    graph.prepare(db)?
    graph.prepare(db)?
    let g = Graph<String, Int>(db, "g")
    for k in ["a", "A", "b", "c", "d"] {
        g.addNode(k, "é")?
    }
    g.addEdge("a", "knows", "b", 0)?
    g.addEdge("a", "knows", "b", 1)?
    g.addEdge("b", "knows", "c", 2)?
    g.addEdge("c", "knows", "d", 3)?
    g.addEdge("d", "knows", "a", 3)?
    g.addEdge("b", "knows", "a", 4)?
    g.addEdge("b", "likes", "a", 5)?
    print("edges ${(g.edges("a", direction = Direction.In)?).filter({ it.from == "b" }).map({ "${it.from} ${it.type} ${it.to}${it.item}" })} around ${g.neighbours("b", direction = Direction.Both)?} again ${(g.edges("a")?)[0].item}")
    print("path ${g.shortestPath("a", "d")? ?? []} back ${g.shortestPath("a", "d", direction = Direction.Both)? ?? []} none ${g.shortestPath("a", "A")? == null} reach ${g.reachable("a", 2)?}")
    print("removed ${g.removeNode("b")?} ${g.neighbours("a")?} refused ${g.addEdge("a", "knows", "b", 1).isErr()}")
    return Ok(Unit)
}

fun measures(db: Database): Result<Unit> {
    timeseries.prepare(db)?
    let m = TimeSeries(db, "m")
    fun at(seconds: Int): Instant = Instant(1700000000000000000 + seconds * 1000000000)
    m.appendAll("cpu", [Sample(at(40), 3.0), Sample(at(0), 1.0), Sample(at(10), 9.0), Sample(at(10), 2.0)])?
    m.append("cpu", at(40), 4.0)?
    m.append("Cpu", at(0), 7.0)?
    m.append("cpu ", at(0), 8.0)?
    print("points ${(m.range("cpu", at(0), at(41))?).map({ it.value })} latest ${(m.latest("cpu")?)?.value ?? 0.0} series ${m.series()?}")
    var folds = List<String>()
    for by in [Aggregate.Avg, Aggregate.Min, Aggregate.Max, Aggregate.Sum, Aggregate.Count, Aggregate.First, Aggregate.Last] {
        folds.add("$by ${(m.aggregate("cpu", at(0), at(100), 1min, by)?).map({ it.value })}")
    }
    print(folds.join(" "))
    let kept = m.downsample("cpu", "cpu.1m", at(0), at(100), 1min, Aggregate.Max)?
    let first = (m.range("cpu.1m", Instant(0), at(100))?)[0].at
    var many = List<Sample>()
    for i in 0..1200 {
        many.add(Sample(at(i), f64(i)))
    }
    m.appendAll("many", many)?
    m.appendAll("many", many)?
    print("kept $kept at ${(first.nanos - at(0).nanos) / 1000000000} dropped ${m.dropBefore(at(20), series = "cpu")?} many ${(m.range("many", at(0), at(5000))?).count} ${(m.latest("many")?)?.value ?? 0.0}")
    return Ok(Unit)
}

fun messages(db: Database, other: Database): Result<Unit> {
    outbox.prepare(db)?
    db.transaction {
        outbox.add(db, "t", "one", key = "k")?
        outbox.add(db, "t", "two", key = "k")?
        Ok(Unit)
    }?
    let undone: Result<Unit> = db.transaction {
        outbox.add(db, "t", "never")?
        Err(Stop())
    }
    var got = List<String>()
    let relay = outbox.Relay(db, send = { m ->
        got.add(m.payload)
        Ok(Unit)
    })
    let second = outbox.Relay(other, send = { _ -> Ok(Unit) })
    print("outbox ${undone.isErr()} waiting ${outbox.waiting(db)?} sent ${relay.step()?} $got second ${second.step()?}")
    return Ok(Unit)
}

fun refusing(n: Int, broken: Bool): Result<Int> = if n == 4 and broken { Err(Stop()) } else { Ok(n) }

fun work(db: Database): Result<Unit> {
    db.execute("create table dovy_test_out (n bigint not null)")?
    var broken = true
    fun job(): batch.Job = batch.Job("copy", db, params = "p").chunks(
        "all",
        read = batch.items([1, 2, 3, 4, 5]),
        process = { n: Int -> refusing(n, broken) },
        write = { ns: List<Int> ->
            for n in ns {
                db.execute("insert into dovy_test_out (n) values (?)", [SqlValue.Integer(n)])?
            }
            Ok(Unit)
        },
        size = 2,
    )
    let first = job().run()
    print("batch failed ${first.isErr()} rows ${sql.number(db, "select count(*) from dovy_test_out", [])?}")
    broken = false
    let r = job().run()?
    print("batch written ${r.steps[0].written} rows ${sql.number(db, "select count(*) from dovy_test_out", [])?} again ${job().run().isErr()}")
    return Ok(Unit)
}

fun main(): Result<Unit> {
    let db = connect()?
    let other = connect()?
    for t in ["dovy_kv", "dovy_vectors", "dovy_places", "dovy_nodes", "dovy_edges", "dovy_points", "dovy_outbox", "dovy_outbox_relay", "dovy_batch_runs", "dovy_batch_steps", "dovy_batch_skips", "dovy_test_out"] {
        db.execute("drop table if exists $t")?
    }
    keys(db)?
    near(db)?
    places(db)?
    links(db)?
    measures(db)?
    messages(db, other)?
    work(db)?
    return Ok(Unit)
}
"#;

const EXPECTED: &str = r#"get é'\ "2" upper space null
absent false true
cas false false true true
scan [user:1, user:10, user:2] [users, useré]
expired null true new
purge 1 delete true false
taken false
undone true null yes
race 20
L2 [a, a , d, c, b] [1000, 4000, 9000, 20000, 72000]
among [é d] 5 true é a
Cosine [a, b, a , c, d] [0, 200, 400, 1000, 2000]
among [new] 5 true é a
Dot [b, a, a , c, d] [-16000, -2000, -0, -0, 2000]
among [new] 5 true é a
within [paris 0, london 344] moved 0 nearest [paris, london, york]
box [fiji, samoa] polygon [paris] get 48.8566 2.3522 é
edges [b knows a4, b likes a5] around [a, c] again 1
path [a, b, c, d] back [a, d] none true reach [(b, 1), (c, 2)]
removed true [] refused true
points [1, 2, 4] latest 4 series [Cpu, cpu, cpu ]
Avg [1.5, 4] Min [1, 4] Max [2, 4] Sum [3, 4] Count [2, 1] First [1, 4] Last [2, 4]
kept 2 at -20 dropped 2 many 1201 1200
outbox true waiting 2 sent 2 ["one", "two"] second 0
batch failed true rows 2
batch written 5 rows 5 again true
"#;

fn on_a_server(driver: &str, variable: &str) {
    let Ok(url) = std::env::var(variable) else {
        eprintln!("{variable} is not set: no server to test against");
        return;
    };
    run(driver, &format!("Ok({driver}.Pool({driver}.Config.url(\"{url}\")?, size = 2).database())"));
}

/// The program over `driver`, where `connect` opens a connection of its own.
fn run(driver: &str, connect: &str) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
    let path = |p: &str| root.join(p).display().to_string().replace('\\', "/");
    let tmp = tempfile::tempdir().unwrap();
    let mut manifest = format!(
        "[package]\nname = \"check\"\nversion = \"0.1.0\"\n\n[dependencies]\n{driver} = {{ path = \"{}\" }}\n",
        path(&format!("src/packages/drivers/{driver}")),
    );
    for name in ["kv", "vector", "geo", "graph", "timeseries", "outbox", "batch"] {
        manifest += &format!("{name} = {{ path = \"{}\" }}\n", path(&format!("src/packages/{name}")));
    }
    std::fs::write(tmp.path().join("dovy.toml"), manifest).unwrap();
    std::fs::create_dir(tmp.path().join("src")).unwrap();
    std::fs::write(tmp.path().join("src/main.dovy"), PROGRAM.replace("DRIVER", driver).replace("CONNECT", connect))
        .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("run")
        .current_dir(tmp.path())
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(stdout, EXPECTED);
}

#[test]
fn the_packages_keep_their_data_in_sqlite() {
    run("sqlite", "Ok(sqlite.open(\"models.db\")?)");
}

#[test]
fn the_packages_keep_their_data_in_postgresql() {
    on_a_server("postgres", "DOVY_POSTGRES_URL");
}

#[test]
fn the_packages_keep_their_data_in_mysql() {
    on_a_server("mysql", "DOVY_MYSQL_URL");
}
