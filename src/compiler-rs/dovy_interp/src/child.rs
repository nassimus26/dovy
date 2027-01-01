// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Programs started and left running (`os.start`, chapter 17.12), as the
//! runtime's `process.rs` keeps them: operations 34 to 39 of the `fs`
//! intrinsic. The interpreter runs one fiber at a time, so nothing here
//! waits: an operation that cannot finish yet answers `None`, and the
//! interpreter lets the other fibers run before it asks again. Threads
//! move the bytes of the pipes meanwhile, so the program never waits for
//! the interpreter either.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const NOT_FOUND: i64 = 1;
const PERMISSION_DENIED: i64 = 2;
const INVALID_DATA: i64 = 7;
const UNSUPPORTED: i64 = 8;
const OTHER: i64 = 9;
const CLOSED: i64 = 10;
const BROKEN_PIPE: i64 = 13;

/// What the thread that writes a program's input has done.
#[derive(Default)]
struct Fed {
    /// The chunks written.
    written: AtomicUsize,
    /// The program no longer reads.
    broken: AtomicBool,
}

struct Started {
    child: Child,
    /// It has a group of its own, signalled as a whole.
    group: bool,
    /// To the thread that writes the input; none once it is closed.
    input: Option<Sender<Vec<u8>>>,
    /// The chunks given to that thread.
    sent: usize,
    fed: Arc<Fed>,
    /// From the threads that read the output (0) and the error (1).
    outputs: [Option<Receiver<Vec<u8>>>; 2],
    /// Read from the program and not yet given to the caller.
    pending: [Vec<u8>; 2],
    status: Option<i64>,
}

#[derive(Default)]
struct Table {
    next: i64,
    started: HashMap<i64, Started>,
}

static CHILDREN: Mutex<Option<Table>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Table) -> R) -> R {
    let mut guard = CHILDREN.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Table::default))
}

type Answer = (i64, Vec<u8>);

fn fail(kind: i64) -> Option<Answer> {
    Some((kind * 10000, Vec::new()))
}

fn ok(text: impl Into<Vec<u8>>) -> Option<Answer> {
    Some((0, text.into()))
}

fn failure(e: &std::io::Error) -> Answer {
    let kind = match e.kind() {
        std::io::ErrorKind::NotFound => NOT_FOUND,
        std::io::ErrorKind::PermissionDenied => PERMISSION_DENIED,
        // A missing directory, as the runtime reads it on Windows
        // (`ERROR_PATH_NOT_FOUND`, `ERROR_DIRECTORY`).
        _ if cfg!(windows) && matches!(e.raw_os_error(), Some(3 | 267)) => NOT_FOUND,
        _ => OTHER,
    };
    (kind * 10000 + i64::from(e.raw_os_error().unwrap_or(0)), Vec::new())
}

fn numbers<const N: usize>(text: &[u8]) -> Option<[i64; N]> {
    let text = std::str::from_utf8(text).ok()?;
    let mut out = [0i64; N];
    let mut parts = text.split(' ');
    for slot in &mut out {
        *slot = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

fn exit_code(status: std::process::ExitStatus) -> i64 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.code().map_or_else(|| -i64::from(status.signal().unwrap_or(0)), i64::from)
    }
    #[cfg(not(unix))]
    {
        // An exit code is unsigned on Windows.
        status.code().map_or(0, |c| i64::from(c as u32))
    }
}

/// One operation. `attempt` counts the times the interpreter has asked
/// for this same one, `ticket` is its own between them, and `waited` the
/// time since the first. `None`: not yet, ask again.
pub(crate) fn op(op: i64, a: &str, b: &[u8], attempt: u32, ticket: &mut usize, waited: Duration) -> Option<Answer> {
    let binary = (op / 1000) & 1 != 0;
    match op % 1000 {
        34 => Some(start(a)),
        35 => {
            let (Some([id, which]), Some([max])) = (numbers::<2>(a.as_bytes()), numbers::<1>(b)) else {
                return fail(INVALID_DATA);
            };
            if !(1..=2).contains(&which) || max <= 0 {
                return fail(INVALID_DATA);
            }
            with(|t| read(t, id, which as usize - 1, (max as usize).min(64 * 1024), binary))
        }
        36 => {
            let Some([id]) = numbers::<1>(a.as_bytes()) else { return fail(INVALID_DATA) };
            with(|t| {
                let Some(c) = t.started.get_mut(&id) else { return fail(CLOSED) };
                if attempt == 0 {
                    let Some(input) = &c.input else { return fail(CLOSED) };
                    if b.is_empty() {
                        return ok("");
                    }
                    if c.fed.broken.load(Ordering::Acquire) || input.send(b.to_vec()).is_err() {
                        return Some((BROKEN_PIPE * 10000 + 32, Vec::new()));
                    }
                    c.sent += 1;
                    *ticket = c.sent;
                }
                if c.fed.written.load(Ordering::Acquire) >= *ticket {
                    ok("")
                } else if c.fed.broken.load(Ordering::Acquire) {
                    Some((BROKEN_PIPE * 10000 + 32, Vec::new()))
                } else {
                    None
                }
            })
        }
        37 => {
            let Some([id, which]) = numbers::<2>(a.as_bytes()) else { return fail(INVALID_DATA) };
            with(|t| match which {
                0 => {
                    if let Some(c) = t.started.get_mut(&id) {
                        c.input = None;
                    }
                    ok("")
                }
                1 | 2 => {
                    if let Some(c) = t.started.get_mut(&id) {
                        c.outputs[which as usize - 1] = None;
                        c.pending[which as usize - 1].clear();
                    }
                    ok("")
                }
                // Given up: killed (3), or left to run on (4).
                3 | 4 => {
                    if let Some(mut c) = t.started.remove(&id)
                        && which == 3
                    {
                        kill_group(c.child.id(), c.group);
                        if c.status.is_none() {
                            let _ = c.child.kill();
                            let _ = c.child.wait();
                        }
                    }
                    ok("")
                }
                _ => fail(INVALID_DATA),
            })
        }
        38 => {
            let (Some([id]), Some([ms])) = (numbers::<1>(a.as_bytes()), numbers::<1>(b)) else {
                return fail(INVALID_DATA);
            };
            with(|t| {
                let Some(c) = t.started.get_mut(&id) else { return fail(CLOSED) };
                if c.status.is_none() {
                    c.status = match c.child.try_wait() {
                        Ok(Some(s)) => Some(exit_code(s)),
                        Ok(None) => None,
                        Err(_) => Some(0),
                    };
                }
                match c.status {
                    Some(s) => ok(s.to_string()),
                    None if ms >= 0 && waited >= Duration::from_millis(ms as u64) => ok(""),
                    None => None,
                }
            })
        }
        39 => {
            let (Some([id]), Some([number])) = (numbers::<1>(a.as_bytes()), numbers::<1>(b)) else {
                return fail(INVALID_DATA);
            };
            with(|t| {
                let Some(c) = t.started.get_mut(&id) else { return fail(CLOSED) };
                if c.status.is_some() && !c.group {
                    return ok("");
                }
                if number == 0 {
                    kill_group(c.child.id(), c.group);
                    if c.status.is_none() {
                        let _ = c.child.kill();
                    }
                    return ok("");
                }
                signal(c.child.id(), c.group, number)
            })
        }
        _ => fail(UNSUPPORTED),
    }
}

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

/// Give `cmd`, which starts `program`, its arguments. For a batch file on
/// Windows they are written as the runtime writes them (chapter 17.2):
/// `cmd.exe` reads the line before the file does, so every argument is
/// quoted, where Rust quotes only those that need it.
#[cfg(windows)]
pub(crate) fn add_args(cmd: &mut Command, program: &str, args: &[String]) {
    use std::os::windows::process::CommandExt;
    let lower = program.to_ascii_lowercase();
    if !(lower.ends_with(".bat") || lower.ends_with(".cmd")) {
        cmd.args(args);
        return;
    }
    for arg in args {
        if arg.contains(['\r', '\n']) {
            // It would end the command: Rust refuses to start the program.
            cmd.arg(arg);
        } else {
            cmd.raw_arg(batch_arg(arg));
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn add_args(cmd: &mut Command, _program: &str, args: &[String]) {
    cmd.args(args);
}

/// `arg` in the command line of a batch file: in quotes, a quote written
/// twice after twice its backslashes, and `%` followed by an empty
/// variable, so that no name after it is replaced.
#[cfg(any(windows, test))]
fn batch_arg(arg: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes));
                out.push_str("\"\"");
            }
            '%' => out.push_str("%%cd:~,%"),
            _ => out.push(c),
        }
        slashes = if c == '\\' { slashes + 1 } else { 0 };
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out.push('"');
    out
}

/// `cmd` starts its program in a group of its own (a process group on
/// Unix; the interpreter has no job for it on Windows, where only the
/// program itself is ended).
pub(crate) fn own_group(cmd: &mut Command, group: bool) {
    #[cfg(unix)]
    if group {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = (cmd, group);
}

/// End every program of the group of process `pid`, when it has one.
pub(crate) fn kill_group(pid: u32, group: bool) {
    #[cfg(unix)]
    if group {
        // SAFETY: the group has the number of its first process, which no
        // other gets while the group has a member.
        unsafe { kill(-(pid as i32), 9) };
    }
    #[cfg(not(unix))]
    let _ = (pid, group);
}

#[cfg(unix)]
fn signal(pid: u32, group: bool, number: i64) -> Option<Answer> {
    if !(1..=64).contains(&number) {
        return fail(INVALID_DATA);
    }
    let to = if group { -(pid as i32) } else { pid as i32 };
    // SAFETY: the process is this one's child and was not waited for, so
    // the number is still its own; so is a group's while it has a member.
    if unsafe { kill(to, number as i32) } != 0 {
        let e = std::io::Error::last_os_error();
        // It has ended: nothing to tell.
        if e.raw_os_error() != Some(3) {
            return Some(failure(&e));
        }
    }
    ok("")
}

#[cfg(not(unix))]
fn signal(_pid: u32, _group: bool, _number: i64) -> Option<Answer> {
    fail(UNSUPPORTED)
}

/// The bytes still missing from the UTF-8 sequence `bytes` ends in.
fn cut_tail(bytes: &[u8]) -> usize {
    for back in 1..=bytes.len().min(3) {
        let b = bytes[bytes.len() - back];
        if b & 0xc0 == 0x80 {
            continue;
        }
        let length = match b {
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => 1,
        };
        return length.max(back) - back;
    }
    0
}

fn read(t: &mut Table, id: i64, k: usize, max: usize, binary: bool) -> Option<Answer> {
    let Some(c) = t.started.get_mut(&id) else { return fail(CLOSED) };
    let Some(rx) = &c.outputs[k] else { return fail(CLOSED) };
    // What has arrived; in text, also the rest of a character cut at the
    // end of it.
    loop {
        let incomplete = !binary && cut_tail(&c.pending[k]) > 0;
        if !c.pending[k].is_empty() && !incomplete {
            break;
        }
        match rx.try_recv() {
            Ok(chunk) => c.pending[k].extend_from_slice(&chunk),
            Err(TryRecvError::Empty) => return None,
            // The end: what is left, and then nothing.
            Err(TryRecvError::Disconnected) => break,
        }
    }
    let pending = &mut c.pending[k];
    let mut n = pending.len().min(max);
    if !binary && n < pending.len() {
        // Not cut inside a character.
        while n < pending.len() && pending[n] & 0xc0 == 0x80 {
            n += 1;
        }
    }
    let got: Vec<u8> = pending.drain(..n).collect();
    if binary { ok(got) } else { ok(String::from_utf8_lossy(&got).into_owned()) }
}

fn start(a: &str) -> Answer {
    if a.contains('\0') {
        return (INVALID_DATA * 10000, Vec::new());
    }
    let mut rest = a.as_bytes();
    let mut field = || -> Option<String> {
        let colon = rest.iter().position(|c| *c == b':')?;
        let len: usize = std::str::from_utf8(&rest[..colon]).ok()?.parse().ok()?;
        let text = std::str::from_utf8(rest.get(colon + 1..colon + 1 + len)?).ok()?.to_string();
        rest = &rest[colon + 1 + len..];
        Some(text)
    };
    let parsed = (|| {
        let _deadline: i64 = field()?.parse().ok()?;
        // 1: an empty environment; 2: a group of its own.
        let flags: i64 = field()?.parse().ok()?;
        let (clear, group) = (flags & 1 != 0, flags & 2 != 0);
        let streams: i64 = field()?.parse().ok()?;
        let dir = field()?;
        let program = field()?;
        let n: usize = field()?.parse().ok()?;
        let args = (0..n).map(|_| field()).collect::<Option<Vec<_>>>()?;
        let n: usize = field()?.parse().ok()?;
        let env = (0..n).map(|_| field()).collect::<Option<Vec<_>>>()?;
        if !(100..=163).contains(&streams) || program.is_empty() {
            return None;
        }
        let paths = [field()?, field()?, field()?];
        let modes = [0, 1, 2].map(|k| ((streams - 100) >> (2 * k)) & 3);
        if (0..3).any(|k| modes[k] == 2 && paths[k].is_empty()) || env.iter().any(|e| e.starts_with('=')) {
            return None;
        }
        Some((clear, group, modes, paths, dir, program, args, env))
    })();
    let Some((clear, group, modes, paths, dir, program, args, env)) = parsed else {
        return (INVALID_DATA * 10000, Vec::new());
    };
    let mut cmd = Command::new(&program);
    add_args(&mut cmd, &program, &args);
    if clear {
        cmd.env_clear();
    }
    for e in &env {
        match e.split_once('=') {
            Some((k, v)) => cmd.env(k, v),
            None => cmd.env_remove(e),
        };
    }
    if !dir.is_empty() {
        cmd.current_dir(&dir);
    }
    own_group(&mut cmd, group);
    let mut stdio = Vec::new();
    for k in 0..3 {
        stdio.push(match modes[k] {
            0 => Stdio::piped(),
            1 => Stdio::inherit(),
            // A file: read as the input, made or emptied as an output.
            2 => {
                let file = if k == 0 { std::fs::File::open(&paths[k]) } else { std::fs::File::create(&paths[k]) };
                match file {
                    Ok(f) => Stdio::from(f),
                    Err(e) => return failure(&e),
                }
            }
            _ => Stdio::null(),
        });
    }
    let mut stdio = stdio.into_iter();
    cmd.stdin(stdio.next().unwrap_or_else(Stdio::null));
    cmd.stdout(stdio.next().unwrap_or_else(Stdio::null));
    cmd.stderr(stdio.next().unwrap_or_else(Stdio::null));
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return failure(&e),
    };
    let fed = Arc::new(Fed::default());
    let input = child.stdin.take().map(|mut w| {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let fed = fed.clone();
        std::thread::spawn(move || {
            for chunk in rx {
                if w.write_all(&chunk).and_then(|()| w.flush()).is_err() {
                    fed.broken.store(true, Ordering::Release);
                    break;
                }
                fed.written.fetch_add(1, Ordering::AcqRel);
            }
        });
        tx
    });
    let reader = |r: Option<Box<dyn Read + Send>>| {
        let mut r = r?;
        let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 65536];
            while let Ok(n) = r.read(&mut chunk) {
                if n == 0 || tx.send(chunk[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        Some(rx)
    };
    let out = reader(child.stdout.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let err = reader(child.stderr.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let pid = child.id();
    let flags = format!(" {} {} {}", u8::from(input.is_some()), u8::from(out.is_some()), u8::from(err.is_some()));
    let id = with(|t| {
        t.next += 1;
        let id = t.next;
        t.started.insert(
            id,
            Started {
                child,
                group,
                input,
                sent: 0,
                fed,
                outputs: [out, err],
                pending: [Vec::new(), Vec::new()],
                status: None,
            },
        );
        id
    });
    (0, format!("{id} {pid}{flags}").into_bytes())
}

#[cfg(test)]
mod tests {
    use super::batch_arg;

    #[test]
    fn arguments_of_a_batch_file_are_quoted() {
        assert_eq!(batch_arg("plain"), "\"plain\"");
        assert_eq!(batch_arg("a\"b"), "\"a\"\"b\"");
        assert_eq!(batch_arg("50%"), "\"50%%cd:~,%\"");
        assert_eq!(batch_arg("dir\\"), "\"dir\\\\\"");
        assert_eq!(batch_arg(""), "\"\"");
    }
}
