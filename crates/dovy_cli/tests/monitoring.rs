// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What `tools/monitoring/` holds, in the real tools (chapters 20.9 and
//! 20.10): Prometheus scrapes a program and takes the alert rules, Grafana
//! takes the dashboard and answers each of its queries, and an
//! OpenTelemetry collector takes the program's profiles. The three run in
//! Docker; without it, or without their images, the test says so and
//! passes, unless `DOVY_MONITORING=required`, which fetches them.

#![cfg(target_os = "linux")]

use serde_json::{Value, json};
use std::io::{BufRead as _, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const PROMETHEUS: &str = "prom/prometheus:v3.17.0";
const GRAFANA: &str = "grafana/grafana-oss:13.0.2";
const COLLECTOR: &str = "otel/opentelemetry-collector-contrib:0.167.0";

fn docker(args: &[&str]) -> Output {
    Command::new("docker").args(args).output().unwrap()
}

fn said(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}

/// Whether Docker runs and has the images.
fn ready() -> bool {
    let required = std::env::var("DOVY_MONITORING").is_ok_and(|v| v == "required");
    let runs = Command::new("docker").arg("info").output().is_ok_and(|o| o.status.success());
    if !runs {
        assert!(!required, "DOVY_MONITORING=required, and Docker does not run");
        eprintln!("SKIPPED: Docker does not run");
        return false;
    }
    for image in [PROMETHEUS, GRAFANA, COLLECTOR] {
        if docker(&["image", "inspect", image]).status.success() {
            continue;
        }
        if !required {
            eprintln!("SKIPPED: no image {image} here (`docker pull {image}`, or DOVY_MONITORING=required)");
            return false;
        }
        let pulled = docker(&["pull", "-q", image]);
        assert!(pulled.status.success(), "{image}: {}", said(&pulled));
    }
    true
}

/// A container of the test, ended with it. It shares the machine's network,
/// where the program listens on 127.0.0.1 only.
struct Container(String);

impl Container {
    fn start(name: &str, options: &[&str], image: &str, args: &[&str]) -> Container {
        let name = format!("dovy-{name}-{}", std::process::id());
        let mut all = vec!["run", "-d", "--rm", "--network", "host", "--name", &name];
        all.extend(options);
        all.push(image);
        all.extend(args);
        let started = docker(&all);
        assert!(started.status.success(), "{}", said(&started));
        Container(name)
    }

    fn logs(&self) -> String {
        said(&docker(&["logs", "--tail", "40", &self.0]))
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        docker(&["rm", "-f", &self.0]);
    }
}

/// The program of the test, ended with it.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A port nothing listens on.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// An HTTP request to this machine: the status and the body, or none when
/// nothing answers yet.
fn http(port: u16, method: &str, path: &str, body: &str) -> Option<(u16, String)> {
    let mut to = TcpStream::connect(("127.0.0.1", port)).ok()?;
    to.set_read_timeout(Some(Duration::from_secs(20))).ok()?;
    // HTTP/1.0: the body comes whole and ends with the connection. The
    // user is Grafana's own of a fresh installation, admin:admin.
    write!(
        to,
        "{method} {path} HTTP/1.0\r\nHost: 127.0.0.1\r\nAuthorization: Basic YWRtaW46YWRtaW4=\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .ok()?;
    let mut all = Vec::new();
    to.read_to_end(&mut all).ok()?;
    let all = String::from_utf8_lossy(&all).into_owned();
    let (head, body) = all.split_once("\r\n\r\n")?;
    Some((head.split(' ').nth(1)?.parse().ok()?, body.to_owned()))
}

/// Ask until `done` takes the answer, for a minute at most.
fn until<T>(what: &str, logs: &dyn Fn() -> String, mut ask: impl FnMut() -> Result<T, String>) -> T {
    let start = Instant::now();
    loop {
        match ask() {
            Ok(v) => return v,
            Err(e) if start.elapsed() > Duration::from_secs(60) => panic!("{what}: {e}\n{}", logs()),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}

fn get(port: u16, path: &str) -> Result<Value, String> {
    let (status, body) = http(port, "GET", path, "").ok_or("no answer")?;
    if status != 200 {
        return Err(format!("{status}: {body}"));
    }
    serde_json::from_str(&body).map_err(|e| format!("{e}: {body}"))
}

fn tools() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/monitoring").canonicalize().unwrap()
}

#[test]
fn the_dashboard_the_rules_and_the_profiles_work_in_the_real_tools() {
    if !ready() {
        return;
    }
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR")).canonicalize().unwrap().join("monitoring");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("profiles")).unwrap();
    // The containers run as users of their own.
    std::fs::set_permissions(tmp.join("profiles"), std::os::unix::fs::PermissionsExt::from_mode(0o777)).unwrap();

    // The rules by themselves, on made-up series.
    let rules = format!("{}:/rules:ro", tools().display());
    let checked = docker(&[
        "run",
        "--rm",
        "-v",
        &rules,
        "-w",
        "/rules",
        "--entrypoint",
        "promtool",
        PROMETHEUS,
        "test",
        "rules",
        "dovy-runtime-alerts.test.yml",
    ]);
    assert!(checked.status.success(), "{}", said(&checked));

    let (scraped, prometheus, grafana, collector) = (free_port(), free_port(), free_port(), free_port());
    std::fs::write(
        tmp.join("collector.yaml"),
        format!(
            "receivers:\n  otlp:\n    protocols:\n      http:\n        endpoint: 127.0.0.1:{collector}\n\
             exporters:\n  file:\n    path: /profiles/received.json\n    flush_interval: 200ms\n\
             service:\n  telemetry:\n    metrics:\n      level: none\n\
             \x20 pipelines:\n    profiles:\n      receivers: [otlp]\n      exporters: [file]\n"
        ),
    )
    .unwrap();
    let collecting = Container::start(
        "collector",
        &[
            "-v",
            &format!("{}:/etc/collector.yaml:ro", tmp.join("collector.yaml").display()),
            "-v",
            &format!("{}:/profiles", tmp.join("profiles").display()),
        ],
        COLLECTOR,
        &["--config", "/etc/collector.yaml", "--feature-gates", "service.profilesSupport"],
    );
    until("the collector", &|| collecting.logs(), || {
        TcpStream::connect(("127.0.0.1", collector)).map_err(|e| e.to_string())
    });

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/monitoring/watched.dovy");
    let program = tmp.join("watched");
    let built =
        Command::new(env!("CARGO_BIN_EXE_dovy")).arg("build").arg(source).arg("-o").arg(&program).output().unwrap();
    assert!(built.status.success(), "{}", said(&built));
    let mut watched = Running(
        Command::new(&program)
            .args([scraped.to_string(), format!("http://127.0.0.1:{collector}")])
            .env("DOVY_THREADS", "3")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut line = String::new();
    std::io::BufReader::new(watched.0.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
    assert_eq!(line.trim(), scraped.to_string());

    std::fs::write(
        tmp.join("prometheus.yml"),
        format!(
            "global:\n  scrape_interval: 1s\n  evaluation_interval: 1s\nrule_files: [/rules/dovy-runtime-alerts.yml]\n\
             scrape_configs:\n  - job_name: dovy\n    static_configs:\n      - targets: ['127.0.0.1:{scraped}']\n"
        ),
    )
    .unwrap();
    let scraping = Container::start(
        "prometheus",
        &["-v", &rules, "-v", &format!("{}:/etc/prometheus/prometheus.yml:ro", tmp.join("prometheus.yml").display())],
        PROMETHEUS,
        &["--config.file=/etc/prometheus/prometheus.yml", &format!("--web.listen-address=127.0.0.1:{prometheus}")],
    );
    let showing = Container::start(
        "grafana",
        &[
            "-e",
            &format!("GF_SERVER_HTTP_PORT={grafana}"),
            "-e",
            "GF_SERVER_HTTP_ADDR=127.0.0.1",
            "-e",
            "GF_ANALYTICS_REPORTING_ENABLED=false",
            "-e",
            "GF_ANALYTICS_CHECK_FOR_UPDATES=false",
            "-e",
            "GF_PLUGINS_PREINSTALL_DISABLED=true",
        ],
        GRAFANA,
        &[],
    );

    // Prometheus takes the scraped page and every rule.
    until("the scrape", &|| scraping.logs(), || {
        let t = &get(prometheus, "/api/v1/targets")?["data"]["activeTargets"][0];
        if t["health"] == "up" { Ok(()) } else { Err(t.to_string()) }
    });
    until("the rules", &|| scraping.logs(), || {
        let answer = get(prometheus, "/api/v1/rules")?;
        let rules = answer["data"]["groups"][0]["rules"].as_array().cloned().unwrap_or_default();
        if !rules.is_empty() && rules.iter().all(|r| r["health"] == "ok") { Ok(()) } else { Err(answer.to_string()) }
    });

    // Grafana takes the dashboard as its import does, and each query of
    // each panel gives numbers.
    until("Grafana", &|| showing.logs(), || get(grafana, "/api/health"));
    let post = |path: &str, body: Value| {
        let (status, text) = http(grafana, "POST", path, &body.to_string()).unwrap();
        assert_eq!(status, 200, "{path}: {text}");
        serde_json::from_str::<Value>(&text).unwrap()
    };
    let made = post(
        "/api/datasources",
        json!({"name": "Prometheus", "type": "prometheus", "access": "proxy",
               "url": format!("http://127.0.0.1:{prometheus}"), "isDefault": true}),
    );
    let source = made["datasource"]["uid"].as_str().unwrap().to_owned();
    let dashboard: Value =
        serde_json::from_str(&std::fs::read_to_string(tools().join("dovy-runtime-dashboard.json")).unwrap()).unwrap();
    post("/api/dashboards/db", json!({"dashboard": dashboard, "overwrite": true}));
    let kept = &get(grafana, "/api/dashboards/uid/dovy-runtime").unwrap()["dashboard"];
    let panels = kept["panels"].as_array().unwrap();
    let mut queries = 0;
    for p in panels {
        for t in p["targets"].as_array().unwrap_or(&Vec::new()) {
            let shown = t["expr"].as_str().unwrap();
            // As Grafana fills them in: the one job, every instance.
            let expr = shown.replace("$job", "dovy").replace("$instance", ".+").replace("$__rate_interval", "4s");
            assert!(!expr.contains('$'), "a variable the dashboard does not define: {shown}");
            queries += 1;
            // Budgets are the program's own to make, and it makes none.
            let needed = !shown.contains("_budget_");
            until(&format!("{}: {shown}", p["title"]), &|| showing.logs(), || {
                let body = json!({"from": "now-1m", "to": "now", "queries": [
                    {"refId": "A", "datasource": {"uid": source}, "expr": expr, "range": true, "maxDataPoints": 100, "intervalMs": 1000}
                ]});
                let (status, text) = http(grafana, "POST", "/api/ds/query", &body.to_string()).ok_or("no answer")?;
                let answer: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                let result = &answer["results"]["A"];
                if status != 200 || !result["error"].is_null() {
                    return Err(text);
                }
                let numbers = result["frames"][0]["data"]["values"][1].as_array().map_or(0, Vec::len);
                if numbers > 0 || !needed { Ok(()) } else { Err(text) }
            });
        }
    }
    assert!(queries > 25, "{queries} queries");

    // The collector understood the profiles: it wrote each down again from
    // its own form of it, names included.
    let received = tmp.join("profiles/received.json");
    until("the profiles", &|| collecting.logs(), || {
        let text = std::fs::read_to_string(&received).map_err(|e| e.to_string())?;
        let missing: Vec<&str> =
            ["cpu", "off_cpu", "allocated_space", "dovy.wait", "\"work\"", "\"build\"", "watched.dovy", "trees"]
                .into_iter()
                .filter(|w| !text.contains(w))
                .collect();
        if missing.is_empty() { Ok(()) } else { Err(format!("no {missing:?} in {}", &text[..text.len().min(3000)])) }
    });
}
