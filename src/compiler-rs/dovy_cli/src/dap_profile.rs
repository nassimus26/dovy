// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The profilers in the debugger (chapter 20.9): what `dovy dap` answers to
//! `dovy/startProfile` and `dovy/stopProfile`, which lldb-dap does not know.
//!
//! The recorder is the one of `dovy profile`, `dovy-monitor`, run on the
//! process that is debugged; closing what it reads ends the recording. It
//! asks the program itself, which answers only while it runs: a program
//! that is stopped is said to be, at once, instead of waited for. While a
//! recording runs, the program is told how long each stop lasted, just
//! before it goes on, and leaves that time out.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::{Value, json};

use crate::dap::Link;

/// What can be recorded: the `dovyProfileKinds` of the adapter's
/// capabilities, by which an editor knows that it can ask.
pub const KINDS: [&str; 4] = ["cpu", "wall", "memory", "locks"];

/// The recorder interrupts the program's threads with the first and wakes
/// the program with the second: both are the program's own, and lldb stops
/// at `SIGURG` on Linux unless told otherwise.
pub const PASS_SIGNALS: &str = "process handle -p true -s false -n false SIGPROF SIGURG";

/// The requests after which a stopped program goes on.
const RESUMES: [&str; 6] = ["continue", "next", "stepIn", "stepOut", "stepBack", "reverseContinue"];

/// What a recording is doing; a request is the one to answer.
enum Phase {
    Starting(Value),
    Recording,
    /// Told to end; the program is being read.
    Reading(Option<Value>),
    /// The program was read, the recording is being worked out.
    Read(Option<Value>),
    /// The answer to the next `dovy/stopProfile`.
    Done(Value),
}

struct Job {
    number: usize,
    kind: String,
    path: PathBuf,
    recorder: Child,
    /// Closed to end the recording.
    input: Option<ChildStdin>,
    phase: Phase,
}

impl Job {
    fn kill(mut self) {
        let _ = self.recorder.kill();
        let _ = self.recorder.wait();
    }
}

#[derive(Default)]
struct State {
    cwd: Option<PathBuf>,
    /// What lldb-dap takes a command line by, `` ` `` unless told otherwise.
    prefix: Option<String>,
    pid: Option<i64>,
    program: String,
    ended: bool,
    /// The program was let go after its launch or its attachment.
    began: bool,
    /// Since when it is stopped.
    stopped: Option<Instant>,
    /// The request that last let it go on.
    resumed: Option<i64>,
    made: usize,
    job: Option<Job>,
}

pub struct Profiles {
    link: Arc<Link>,
    state: Mutex<State>,
}

impl Profiles {
    pub fn new(link: Arc<Link>) -> Arc<Profiles> {
        Arc::new(Profiles { link, state: Mutex::new(State::default()) })
    }

    /// See a request of the editor before lldb-dap does; true when it is
    /// answered here.
    pub fn asked(self: &Arc<Self>, request: &Value) -> bool {
        let command = request["command"].as_str().unwrap_or("");
        match command {
            "dovy/startProfile" => self.start(request),
            "dovy/stopProfile" => self.stop(request),
            "launch" | "attach" => {
                let mut s = self.state.lock().unwrap();
                s.cwd = request["arguments"]["cwd"].as_str().map(PathBuf::from);
                s.prefix = request["arguments"]["commandEscapePrefix"].as_str().map(str::to_string);
                return false;
            }
            _ if RESUMES.contains(&command) => {
                self.resuming(request["seq"].as_i64());
                return false;
            }
            _ => return false,
        }
        true
    }

    /// See a message of lldb-dap; true when it was changed.
    pub fn heard(&self, message: &mut Value) -> bool {
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        if message["type"] == "response" {
            let done = message["success"] == true;
            match text(&message["command"]).as_str() {
                "initialize" if done => {
                    if !message["body"].is_object() {
                        message["body"] = json!({});
                    }
                    message["body"]["dovyProfileKinds"] = json!(KINDS);
                    return true;
                }
                "configurationDone" if done => self.state.lock().unwrap().began = true,
                _ if !done => {
                    let mut s = self.state.lock().unwrap();
                    if s.resumed.is_some() && s.resumed == message["request_seq"].as_i64() {
                        s.stopped = Some(Instant::now());
                        s.resumed = None;
                    }
                }
                _ => {}
            }
        } else if message["type"] == "event" {
            match text(&message["event"]).as_str() {
                "process" => {
                    let mut s = self.state.lock().unwrap();
                    s.pid = message["body"]["systemProcessId"].as_i64();
                    s.program = text(&message["body"]["name"]);
                    (s.ended, s.stopped) = (false, None);
                }
                "stopped" => self.stopped(),
                "continued" => self.state.lock().unwrap().stopped = None,
                "exited" | "terminated" => self.ended(),
                _ => {}
            }
        }
        false
    }

    /// The session is over: nothing is left running.
    pub fn close(&self) {
        let job = self.state.lock().unwrap().job.take();
        if let Some(job) = job {
            job.kill();
        }
    }

    fn start(self: &Arc<Self>, request: &Value) {
        let mut s = self.state.lock().unwrap();
        if let Err(e) = self.try_start(&mut s, request) {
            self.link.reply_error(request, &e);
        }
    }

    fn try_start(self: &Arc<Self>, s: &mut State, request: &Value) -> Result<(), String> {
        let args = &request["arguments"];
        let kind = args["kind"].as_str().unwrap_or("cpu");
        if !KINDS.contains(&kind) {
            return Err(format!("`kind` is cpu, wall, memory or locks, not `{kind}`"));
        }
        if s.ended {
            return Err("the program has ended: there is nothing to record".into());
        }
        let Some(pid) = s.pid.filter(|_| s.began) else {
            return Err("the program does not run yet: start the recording once it does".into());
        };
        if s.job.as_ref().is_some_and(|j| !matches!(j.phase, Phase::Done(_))) {
            return Err("a recording runs already: stop it first".into());
        }
        if s.stopped.is_some() {
            return Err("the program is stopped, and a recording starts while it runs: let it continue, then start the recording".into());
        }
        let recorder = crate::serve::recorder()?;
        s.made += 1;
        let path = match args["path"].as_str() {
            Some(p) => PathBuf::from(p),
            None => self.default_path(s, kind, pid),
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        }
        if cfg!(unix) {
            self.command(s, PASS_SIGNALS);
        }
        let mut command = Command::new(&recorder);
        command.args(["profile", kind, &pid.to_string(), "--until-closed", "--quiet", "-o"]).arg(&path);
        if let Some(hz) = args["hz"].as_i64() {
            command.args(["--hz", &hz.to_string()]);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot run {}: {e}", recorder.display()))?;
        let (output, errors) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let number = s.made;
        s.job = Some(Job {
            number,
            kind: kind.into(),
            path,
            input: child.stdin.take(),
            recorder: child,
            phase: Phase::Starting(request.clone()),
        });
        let me = self.clone();
        std::thread::spawn(move || me.follow(number, &recorder, output, errors));
        Ok(())
    }

    /// `target/profile` of the project the program runs in, else a
    /// directory among the temporary files.
    fn default_path(&self, s: &State, kind: &str, pid: i64) -> PathBuf {
        let cwd = s.cwd.clone().or_else(|| std::env::current_dir().ok()).unwrap_or_default();
        let dir = if cwd.join("dovy.toml").is_file() {
            cwd.join("target").join("profile")
        } else {
            std::env::temp_dir().join("dovy-profile")
        };
        let name = Path::new(&s.program).file_stem().map_or("program".into(), |n| n.to_string_lossy().into_owned());
        dir.join(format!("{name}-{kind}-{pid}-{}.dovyrec", s.made))
    }

    /// Have lldb run a command line.
    fn command(&self, s: &State, line: &str) {
        let prefix = s.prefix.as_deref().unwrap_or("`");
        self.link.ask("evaluate", json!({ "expression": format!("{prefix}{line}"), "context": "repl" }));
    }

    fn stop(&self, request: &Value) {
        let mut s = self.state.lock().unwrap();
        let stopped = s.stopped.is_some();
        let Some(job) = s.job.as_mut() else {
            return self.link.reply_error(request, "nothing is being recorded");
        };
        match &mut job.phase {
            Phase::Done(body) => {
                let body = body.take();
                s.job = None;
                self.link.reply(request, body);
            }
            Phase::Read(waiting @ None) => *waiting = Some(request.clone()),
            _ if stopped => self.link.reply_error(
                request,
                "the program is stopped, and its recording is read while it runs: let it continue, then stop the recording. The time it is stopped does not count",
            ),
            Phase::Recording => {
                job.input = None;
                job.phase = Phase::Reading(Some(request.clone()));
            }
            Phase::Reading(waiting @ None) => *waiting = Some(request.clone()),
            Phase::Starting(_) => self.link.reply_error(request, "the recording has not begun yet"),
            Phase::Reading(_) | Phase::Read(_) => {
                self.link.reply_error(request, "the recording is being stopped already")
            }
        }
    }

    /// The program stopped: what asks it something waits until it goes on,
    /// so who asked is told.
    fn stopped(&self) {
        let mut s = self.state.lock().unwrap();
        s.stopped.get_or_insert_with(Instant::now);
        let Some(job) = s.job.as_mut() else { return };
        match &mut job.phase {
            Phase::Starting(request) => {
                self.link.reply_error(
                    request,
                    "the program stopped before the recording began: let it continue, then start the recording again",
                );
                s.job.take().unwrap().kill();
            }
            Phase::Reading(waiting) => {
                if let Some(request) = waiting.take() {
                    self.link.reply_error(
                        &request,
                        "the program stopped before its recording was read: let it continue, then stop the recording again",
                    );
                }
            }
            _ => {}
        }
    }

    /// The program is about to go on.
    fn resuming(&self, seq: Option<i64>) {
        let mut s = self.state.lock().unwrap();
        let Some(since) = s.stopped.take() else { return };
        s.resumed = seq;
        if s.job.as_ref().is_some_and(|j| matches!(j.phase, Phase::Recording | Phase::Reading(_))) {
            self.command(&s, &stop_note(since.elapsed().as_nanos()));
        }
    }

    fn ended(&self) {
        let mut s = self.state.lock().unwrap();
        (s.ended, s.pid, s.stopped, s.began) = (true, None, None, false);
        match s.job.as_ref().map(|j| &j.phase) {
            Some(Phase::Starting(request)) => {
                self.link.reply_error(request, "the program ended before the recording began");
                s.job.take().unwrap().kill();
            }
            Some(Phase::Recording) => {
                let job = s.job.take().unwrap();
                self.lost(&job, "the program ended before its recording was stopped, and the recording with it");
                job.kill();
            }
            _ => {}
        }
    }

    fn event(&self, job: &Job, state: &str, message: Option<&str>) {
        let mut body = json!({ "state": state, "kind": job.kind, "path": job.path });
        if let Some(m) = message {
            body["message"] = json!(m);
        }
        self.link.event("dovy/profile", body);
    }

    fn lost(&self, job: &Job, why: &str) {
        self.event(job, "lost", Some(why));
    }

    /// Follow what the recorder of job `number` says, to its end.
    fn follow(&self, number: usize, recorder: &Path, output: impl Read, mut errors: impl Read) {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            let mut s = self.state.lock().unwrap();
            let pid = s.pid;
            let Some(job) = s.job.as_mut().filter(|j| j.number == number) else { continue };
            if line.starts_with("recording: ") {
                if let Phase::Reading(waiting) = &mut job.phase {
                    job.phase = Phase::Read(waiting.take());
                }
            } else if line.starts_with("recording ")
                && let Phase::Starting(request) = std::mem::replace(&mut job.phase, Phase::Recording)
            {
                self.link.reply(&request, json!({ "kind": job.kind, "path": job.path, "processId": pid }));
                self.event(job, "recording", None);
            }
        }
        let mut said = String::new();
        let _ = errors.read_to_string(&mut said);
        let (kind, path, mut done) = {
            let mut s = self.state.lock().unwrap();
            let Some(job) = s.job.as_mut().filter(|j| j.number == number) else { return };
            let ok = job.recorder.wait().is_ok_and(|status| status.success());
            (job.kind.clone(), job.path.clone(), if ok { Ok(()) } else { Err(problem(&said)) })
        };
        let mut body = Value::Null;
        if done.is_ok() {
            done = export(recorder, &path).map(|recording| {
                body = json!({ "kind": kind, "path": path, "recording": recording });
            });
        }
        let mut s = self.state.lock().unwrap();
        if let Some(built) = built(&s.program) {
            body["built"] = json!(built);
        }
        let Some(job) = s.job.take_if(|j| j.number == number) else { return };
        match (&job.phase, done) {
            (Phase::Reading(Some(request)) | Phase::Read(Some(request)), Ok(())) => {
                self.event(&job, "ended", None);
                self.link.reply(request, body);
            }
            (Phase::Starting(request) | Phase::Reading(Some(request)) | Phase::Read(Some(request)), Err(e)) => {
                self.link.reply_error(request, &e);
                if !matches!(job.phase, Phase::Starting(_)) {
                    self.lost(&job, &e);
                }
            }
            (Phase::Reading(None) | Phase::Read(None), Ok(())) => {
                self.event(&job, "ended", None);
                s.job = Some(Job { phase: Phase::Done(body), ..job });
            }
            (_, Err(e)) => self.lost(&job, &e),
            (_, Ok(())) => self.lost(&job, "the recorder ended by itself"),
        }
    }
}

/// What the recorder said that went wrong.
fn problem(said: &str) -> String {
    let said = said.trim();
    let said = said.strip_prefix("error: ").unwrap_or(said);
    if said.contains("unknown option --until-closed") {
        return "this `dovy-monitor` is older than `dovy`, and cannot record for the debugger: use the one of the same release".into();
    }
    if said.is_empty() { "the recorder failed".into() } else { said.into() }
}

/// The recording in `path`, as `dovy profile export --format json` has it.
fn export(recorder: &Path, path: &Path) -> Result<Value, String> {
    let out = Command::new(recorder)
        .args(["profile", "export"])
        .arg(path)
        .args(["--format", "json", "-o", "-"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run {}: {e}", recorder.display()))?;
    if !out.status.success() {
        return Err(problem(&String::from_utf8_lossy(&out.stderr)));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("{} cannot be read: {e}", path.display()))
}

/// When the executable `program` was written, in milliseconds since 1970:
/// a source changed later is not what was recorded.
fn built(program: &str) -> Option<u64> {
    let time = std::fs::metadata(program).ok()?.modified().ok()?;
    Some(time.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64)
}

/// The lldb command that adds a stop of `nanos`, which ends now, to the
/// program's list (`dovy_debug_stops` of the runtime): its count, then the
/// end of each of the last 256 and the length of all stops up to it. It
/// does nothing in a program without the list.
fn stop_note(nanos: u128) -> String {
    format!(
        "script import struct, time; \
         t = lldb.debugger.GetSelectedTarget(); p = t.GetProcess(); e = lldb.SBError(); \
         f = t.FindSymbols('dovy_debug_stops'); \
         a = f.GetContextAtIndex(0).GetSymbol().GetStartAddress().GetLoadAddress(t) if f.GetSize() else 0; \
         n = p.ReadUnsignedFromMemory(a, 8, e) if a else 0; \
         s = p.ReadUnsignedFromMemory(a + 16 + (n - 1) % 256 * 16, 8, e) if n else 0; \
         w = time.clock_gettime_ns(time.CLOCK_MONOTONIC) if hasattr(time, 'clock_gettime_ns') else time.perf_counter_ns(); \
         a and p.WriteMemory(a + 8 + n % 256 * 16, struct.pack('<QQ', w, s + {nanos}), e); \
         a and p.WriteMemory(a, struct.pack('<Q', n + 1), e)"
    )
}
