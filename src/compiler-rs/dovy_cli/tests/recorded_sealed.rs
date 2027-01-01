// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Encrypted recordings (chapter 33.4): `dovy run --record --record-key`
//! and `dovy replay --record-key`. The runtime encrypts and decrypts with
//! its own code; the tool that reads the recording uses AWS-LC, so each
//! run here compares the two.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// A program may hang: none runs without a limit.
const LIMIT: Duration = Duration::from_secs(600);

fn finish(mut command: Command) -> Output {
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("dovy starts");
    let started = Instant::now();
    loop {
        if child.try_wait().expect("the program can be waited for").is_some() {
            return child.wait_with_output().unwrap();
        }
        if started.elapsed() > LIMIT {
            let _ = child.kill();
            panic!("still running after {LIMIT:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn dovy(dir: &Path, words: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(option_env!("DOVY_RECORDER").unwrap_or(env!("CARGO_BIN_EXE_dovy")));
    c.args(words).current_dir(dir).env("NO_COLOR", "1").env_remove("RECORDED_VALUE");
    for (k, v) in env {
        c.env(k, v);
    }
    finish(c)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn project(name: &str, program: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dovy-sealed-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), program).unwrap();
    dir
}

const PROGRAM: &str = "import fs

fun main(args: List<String>) {
    let text = fs.readText(\"in.txt\").ok() ?? \"none\"
    print(\"$args ${text.byteCount} ${text.take(12)} ${text.hash()}\")
    for size in [0, 1, 15, 16, 17, 63, 64, 65, 16383, 16384, 16385] {
        print(\"$size ${fs.readBytes(\"$size.bin\").ok()?.count ?? -1}\")
    }
}
";

const SECRET: &str = "a password in a file";

/// The program recorded into `t.dovytrace` under the key `my.key`, and
/// what it printed.
fn recorded(name: &str) -> (PathBuf, String) {
    let dir = project(name, PROGRAM);
    // Larger than a part of the recording, and parts of many sizes.
    std::fs::write(dir.join("in.txt"), SECRET.repeat(5000)).unwrap();
    for size in [0usize, 1, 15, 16, 17, 63, 64, 65, 16383, 16384, 16385] {
        std::fs::write(dir.join(format!("{size}.bin")), vec![0xff; size]).unwrap();
    }
    let words = ["run", "--record", "t.dovytrace", "--record-key", "my.key", "t.dovy", "--", "argument-in-clear"];
    let first = dovy(&dir, &words, &[]);
    let err = text(&first.stderr);
    assert!(first.status.success(), "{err}");
    assert!(err.contains("Wrote a new key to my.key"), "{err}");
    assert!(err.contains("Recorded ") && !err.contains("which stops"), "the recording is whole: {err}");
    (dir, text(&first.stdout))
}

fn holds(bytes: &[u8], what: &str) -> bool {
    bytes.windows(what.len()).any(|w| w == what.as_bytes())
}

#[test]
fn an_encrypted_recording_replays_with_its_key() {
    let (dir, out) = recorded("replays");
    let bytes = std::fs::read(dir.join("t.dovytrace")).unwrap();
    assert!(bytes.len() > 5000 * SECRET.len(), "{} bytes", bytes.len());
    for clear in ["password", "argument-in-clear", "t.dovy", "DOVYTRACE"] {
        assert!(!holds(&bytes, clear), "`{clear}` can be read in the recording");
    }
    let key = std::fs::read(dir.join("my.key")).unwrap();
    assert_eq!(key.len(), 32);
    #[cfg(unix)]
    for file in ["my.key", "t.dovytrace"] {
        let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.join(file)).unwrap().permissions());
        assert_eq!(mode & 0o777, 0o600, "{file}");
    }
    std::fs::write(dir.join("in.txt"), "changed since").unwrap();
    let again = dovy(&dir, &["replay", "t.dovytrace", "--record-key", "my.key"], &[]);
    assert!(again.status.success(), "{}", text(&again.stderr));
    assert_eq!(text(&again.stdout), out);

    // The key is used again, never written, and the same run is encrypted
    // to other bytes.
    let words = ["run", "--record", "u.dovytrace", "--record-key=my.key", "t.dovy"];
    let second = dovy(&dir, &words, &[]);
    assert!(second.status.success() && !text(&second.stderr).contains("Wrote"), "{}", text(&second.stderr));
    assert_eq!(std::fs::read(dir.join("my.key")).unwrap(), key);
    let other = std::fs::read(dir.join("u.dovytrace")).unwrap();
    assert_ne!(other[14..64], bytes[14..64]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_wrong_key_and_a_changed_recording_are_refused() {
    let (dir, _) = recorded("refused");
    let refused = |words: &[&str], why: &str| {
        let out = dovy(&dir, words, &[]);
        let err = text(&out.stderr);
        assert!(!out.status.success() && err.contains(why), "{words:?}: {err}");
        assert_eq!(text(&out.stdout), "");
    };
    let with_key = ["replay", "t.dovytrace", "--record-key", "my.key"];
    refused(&["replay", "t.dovytrace"], "is encrypted: `--record-key FILE` names its key");
    std::fs::write(dir.join("other.key"), [7; 32]).unwrap();
    refused(&["replay", "t.dovytrace", "--record-key", "other.key"], "is encrypted with another key");
    std::fs::write(dir.join("short.key"), "a word").unwrap();
    refused(&["replay", "t.dovytrace", "--record-key", "short.key"], "is a file of 32 bytes");
    refused(&["replay", "t.dovytrace", "--record-key", "absent.key"], "cannot read the key absent.key");
    assert!(!dir.join("absent.key").exists());
    refused(&["run", "--record", "v.dovytrace", "--record-key", "in.txt", "t.dovy"], "is a file of 32 bytes");

    // One bit of a part after the first.
    let bytes = std::fs::read(dir.join("t.dovytrace")).unwrap();
    let mut changed = bytes.clone();
    changed[40_000] ^= 1;
    std::fs::write(dir.join("t.dovytrace"), &changed).unwrap();
    refused(&with_key, "was changed after it was written");
    // A bit of what comes before the parts, which each authenticates.
    let mut changed = bytes.clone();
    changed[15] ^= 1;
    std::fs::write(dir.join("t.dovytrace"), &changed).unwrap();
    refused(&with_key, "is encrypted with another key");

    // A program that was killed leaves a last part cut short: the replay
    // is exact up to there.
    std::fs::write(dir.join("t.dovytrace"), &bytes[..bytes.len() - 5]).unwrap();
    let cut = dovy(&dir, &with_key, &[]);
    assert_eq!(cut.status.code(), Some(72), "{}", text(&cut.stderr));
    assert!(text(&cut.stderr).contains("the recording was cut here"), "{}", text(&cut.stderr));

    // A key for a recording that is not encrypted.
    let plain = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"], &[]);
    assert!(plain.status.success(), "{}", text(&plain.stderr));
    refused(&with_key, "is not encrypted");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_encrypted_recording_keeps_to_its_limit() {
    let (dir, _) = recorded("limit");
    for limit in [8192u64, 60_000, 150_000] {
        let size = limit.to_string();
        let words = ["run", "--record", "t.dovytrace", "--record-key", "my.key", "--record-limit", &size, "t.dovy"];
        let out = dovy(&dir, &words, &[]);
        assert!(text(&out.stderr).contains("it reached `--record-limit`"), "{}", text(&out.stderr));
        let len = std::fs::metadata(dir.join("t.dovytrace")).unwrap().len();
        assert!(len <= limit, "{len} bytes of {limit}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
