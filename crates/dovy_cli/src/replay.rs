// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Recorded runs (chapter 33.4): `dovy run --record` and `dovy replay`.
//!
//! The runtime does the recording and the replay
//! (`crates/dovy_runtime/src/record.rs`, where the file's format is
//! described): this starts the program with `DOVY_RECORD` or `DOVY_REPLAY`
//! in its environment, names the build in the recording, refuses to replay
//! on another build, and says how a recording ended.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::{BuildArgs, Failure};

const MAGIC: &[u8] = b"DOVYTRACE\n";
/// The format and the stage this `dovy` reads, as the runtime writes them.
const FORMAT: u32 = 2;
const STAGE: u32 = 5;
/// An encrypted recording (`--record-key`): what it starts with, its
/// format, the size of what comes before its parts, and the largest part.
const SEALED_MAGIC: &[u8] = b"DOVYCRYPT\n";
const SEALED_FORMAT: u32 = 1;
const SEALED_HEAD: usize = 22;
const PART: usize = 16 * 1024;

/// The ordered operations, from this kind up to `ENDED`: a fiber, an
/// object and a value. The other operations, the inputs and the one that
/// ends a recording, hold a digest and a payload.
const ORDERED: u8 = 0x40;
const ENDED: u8 = 0xF0;
const MARK: u8 = 0xF1;
const LIMIT: u8 = 0xF2;

/// How a recording ended.
#[derive(Debug, PartialEq)]
pub enum End {
    /// The program ended, with this status.
    Ended(i64),
    /// The program reached an operation outside the stage: what it was,
    /// then where, as lines of a trace.
    Mark(String),
    /// `--record-limit` was reached.
    Limit,
    /// The program was stopped before it could say.
    Cut,
}

/// What a recording says about itself.
#[derive(Debug)]
pub struct Recording {
    /// What `dovy run --record` wrote about the build: its identity, then
    /// `key value` lines.
    pub build: String,
    /// The operations before the one that ends it.
    pub operations: u64,
    pub end: End,
}

impl Recording {
    /// The build's identity ([`crate::fingerprint::identity`]).
    pub fn identity(&self) -> &str {
        self.build.lines().next().unwrap_or("")
    }

    fn value(&self, key: &str) -> Option<&str> {
        self.build.lines().skip(1).find_map(|l| l.strip_prefix(key)?.strip_prefix(' '))
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let part = self.bytes.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(part)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn number(&mut self) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let b = *self.take(1)?.first()?;
            v |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }

    fn text(&mut self) -> Option<&'a [u8]> {
        let n = self.number()?;
        self.take(usize::try_from(n).ok()?)
    }
}

/// Read the recording at `path`, with the key of an encrypted one.
pub fn read(path: &Path, key: Option<&[u8; 32]>) -> Result<Recording, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let bytes = match (bytes.starts_with(SEALED_MAGIC), key) {
        (true, Some(key)) => unsealed(key, &bytes),
        (true, None) => Err("is encrypted: `--record-key FILE` names its key"),
        (false, Some(_)) => Err("is not encrypted, and `--record-key` is for one that is"),
        (false, None) => Ok(bytes),
    };
    bytes.and_then(|b| parse(&b)).map_err(|why| format!("{} {why}", path.display()))
}

/// The recording inside an encrypted one, as
/// `crates/dovy_runtime/src/record.rs` seals it. A part cut short ends it,
/// as an operation cut short does.
fn unsealed(key: &[u8; 32], bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    use aws_lc_rs::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
    let mut r = Reader { bytes, at: SEALED_MAGIC.len() };
    let cut = "is cut in its header";
    if r.u32().ok_or(cut)? != SEALED_FORMAT {
        return Err("was written by a newer dovy");
    }
    let start = r.take(8).ok_or(cut)?;
    let head = &bytes[..SEALED_HEAD];
    let key = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).map_err(|_| "cannot be decrypted")?);
    let mut out = Vec::with_capacity(bytes.len());
    let mut n = 0u32;
    while let Some(size) = r.u32() {
        let wrong = if n == 0 {
            "is encrypted with another key than the one `--record-key` names"
        } else {
            "was changed after it was written"
        };
        if size as usize > PART {
            return Err(wrong);
        }
        let Some(part) = r.take(size as usize + CHACHA20_POLY1305.tag_len()) else { break };
        let mut nonce = [0u8; 12];
        nonce[..8].copy_from_slice(start);
        nonce[8..].copy_from_slice(&n.to_le_bytes());
        let mut part = part.to_vec();
        let plain =
            key.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(head), &mut part).map_err(|_| wrong)?;
        out.extend_from_slice(plain);
        n = n.wrapping_add(1);
    }
    Ok(out)
}

/// The key `--record-key` names: the 32 bytes of the file. With `make`, a
/// file that is not there is made, with a new key that its owner only can
/// read; one that is there is never written.
fn sealing_key(path: &Path, make: bool) -> Result<[u8; 32], String> {
    use std::io::Write;
    let shown = path.display();
    if make && !path.exists() {
        let mut key = [0u8; 32];
        aws_lc_rs::rand::fill(&mut key).map_err(|_| "the system gives no random bytes".to_string())?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
            .open(path)
            .and_then(|mut f| f.write_all(&key))
            .map_err(|e| format!("cannot write the key {shown}: {e}"))?;
        eprintln!("Wrote a new key to {shown}: keep it, and apart from the recording");
        return Ok(key);
    }
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read the key {shown}: {e}"))?;
    bytes.try_into().map_err(|_| format!("{shown} is not a key of `--record-key`, which is a file of 32 bytes"))
}

fn parse(bytes: &[u8]) -> Result<Recording, &'static str> {
    if !bytes.starts_with(MAGIC) {
        return Err("is not a recording of `dovy run --record`");
    }
    let mut r = Reader { bytes, at: MAGIC.len() };
    let cut = "is cut in its header";
    let (format, stage) = (r.u32().ok_or(cut)?, r.u32().ok_or(cut)?);
    if format < FORMAT {
        return Err("was written by an older dovy");
    }
    if format > FORMAT || stage > STAGE {
        return Err("was written by a newer dovy");
    }
    // The hash keys, and the digest that says whether a key is the
    // recording's.
    r.take(40).ok_or(cut)?;
    let build = String::from_utf8_lossy(r.text().ok_or(cut)?).into_owned();
    let _target = r.text().ok_or(cut)?;
    // The arguments, which the runtime gives the replayed program.
    for _ in 0..r.number().ok_or(cut)? {
        r.text().ok_or(cut)?;
    }
    let mut operations = 0;
    let mut end = End::Cut;
    // Each operation: its kind, its fiber, its object, then a value for
    // an ordered operation, else the digest of its arguments and its
    // payload. One that is cut ends the recording.
    while let Some(kind) = r.take(1).map(|k| k[0]) {
        let payload = (|| {
            r.number()?;
            r.number()?;
            if (ORDERED..ENDED).contains(&kind) {
                r.number()?;
                return Some(&[][..]);
            }
            r.take(8)?;
            r.text()
        })();
        let Some(payload) = payload else { break };
        match kind {
            ENDED => end = End::Ended(payload.try_into().map_or(0, i64::from_le_bytes)),
            MARK => end = End::Mark(String::from_utf8_lossy(payload).into_owned()),
            LIMIT => end = End::Limit,
            _ => {
                operations += 1;
                continue;
            }
        }
        break;
    }
    Ok(Recording { build, operations, end })
}

/// The bytes `--record-limit` names: a number, or one followed by K, M or
/// G (powers of 1024).
fn limit(text: &str) -> Result<u64, String> {
    let t = text.trim();
    let (digits, unit) = match t.chars().last().map(|c| c.to_ascii_uppercase()) {
        Some('K') => (&t[..t.len() - 1], 1u64 << 10),
        Some('M') => (&t[..t.len() - 1], 1 << 20),
        Some('G') => (&t[..t.len() - 1], 1 << 30),
        _ => (t, 1),
    };
    digits
        .trim()
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(unit))
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("`--record-limit {text}`: a size is a number of bytes, or one followed by K, M or G"))
}

fn absolute(path: &Path) -> Result<PathBuf, String> {
    std::path::absolute(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn identity() -> Result<String, String> {
    crate::BUILD_IDENTITY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or_else(|| "this build cannot be named in a recording".to_string())
}

/// `dovy run --record [FILE]`: build, run with the recording on, and say
/// how the recording ended.
pub fn record(
    mut args: BuildArgs,
    file: &Path,
    size: Option<&str>,
    key: Option<&Path>,
    program: &[String],
) -> Result<ExitCode, Failure> {
    // `dovy run --record main.dovy`: the word after `--record` is the
    // program, not a recording to write over it.
    let mut file = file.to_path_buf();
    if args.path.is_none() && (file.extension().is_some_and(|e| e == "dovy") || file.is_dir()) {
        args.path = Some(std::mem::take(&mut file));
    }
    let size = size.map(limit).transpose()?;
    // Built for recording: the runtime sees the atomic operations.
    dovy_codegen::set_recorded_build(true);
    let outputs = crate::build(&args, true)?;
    let exe = &outputs[0];
    if file.as_os_str().is_empty() {
        file = PathBuf::from(exe.file_stem().unwrap_or_default()).with_extension("dovytrace");
    }
    let file = absolute(&file)?;
    let source = match &args.path {
        Some(p) => absolute(p)?,
        None => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    let build = format!("{}\npath {}\nrelease {}\n", identity()?, source.display(), u8::from(args.release));
    let mut env = vec![("DOVY_RECORD", file.display().to_string()), ("DOVY_RECORD_BUILD", build)];
    if let Some(size) = size {
        env.push(("DOVY_RECORD_LIMIT", size.to_string()));
    }
    let sealed = key.map(|k| sealing_key(k, true)).transpose()?;
    if let Some(key) = key {
        env.push(("DOVY_RECORD_KEY", absolute(key)?.display().to_string()));
    }
    let code = crate::run_with(exe, program, &env)?;
    match read(&file, sealed.as_ref()) {
        Ok(r) => {
            let shown = file.display();
            let n = r.operations;
            match r.end {
                End::Ended(_) => eprintln!("Recorded {n} operations to {shown}"),
                End::Mark(what) => eprintln!(
                    "Recorded {n} operations to {shown}, which stops at operation {}: {what}\n\
                     `dovy replay` is exact up to there",
                    n + 1
                ),
                End::Limit => eprintln!(
                    "Recorded {n} operations to {shown}, which stops there: it reached `--record-limit`\n\
                     `dovy replay` is exact up to there"
                ),
                End::Cut => eprintln!(
                    "Recorded {n} operations to {shown}; the program was stopped before the recording was whole"
                ),
            }
        }
        Err(e) => eprintln!("error: the run left no recording: {e}"),
    }
    Ok(code)
}

/// `dovy replay FILE`: build what the recording names, refuse another
/// build, and run it on the recording.
pub fn replay(
    file: &Path,
    mut args: BuildArgs,
    until: Option<u64>,
    sealed: Option<&Path>,
    secrets: Option<&Path>,
) -> Result<ExitCode, Failure> {
    if until == Some(0) {
        return Err("`--until 0`: operations are numbered from 1".to_string().into());
    }
    let recording = read(file, sealed.map(|k| sealing_key(k, false)).transpose()?.as_ref())?;
    if let Some(secrets) = secrets.filter(|s| !s.is_file()) {
        return Err(format!("`--secrets {}`: no such file", secrets.display()).into());
    }
    // The digests' key is beside the recording, never in it.
    let key = key_file(file);
    if !key.is_file() {
        return Err(format!(
            "the recording's key {} is missing: a recording is replayed with the key written beside it",
            key.display()
        )
        .into());
    }
    if args.path.is_none() {
        args.path = recording.value("path").map(PathBuf::from);
    }
    args.release |= recording.value("release") == Some("1");
    // Built as the recorded program was.
    dovy_codegen::set_recorded_build(true);
    let outputs = crate::build(&args, true)?;
    let now = identity()?;
    if now != recording.identity() {
        return Err(format!(
            "{} was recorded by another build of this program (build {}, this one is {}): \
             `dovy replay` runs the build that was recorded, from the same sources, with the same options \
             and the same `dovy`",
            file.display(),
            short(recording.identity()),
            short(&now)
        )
        .into());
    }
    let mut env = vec![("DOVY_REPLAY", absolute(file)?.display().to_string())];
    if let Some(secrets) = secrets {
        env.push(("DOVY_REPLAY_SECRETS", absolute(secrets)?.display().to_string()));
    }
    if let Some(n) = until {
        env.push(("DOVY_REPLAY_UNTIL", n.to_string()));
    }
    if let Some(key) = sealed {
        env.push(("DOVY_RECORD_KEY", absolute(key)?.display().to_string()));
    }
    let code = crate::run_status(&outputs[0], &[], &env)?;
    if until.is_some() && code == Some(REACHED) {
        // The replay stopped where it was asked to, and said where.
        return Ok(ExitCode::SUCCESS);
    }
    if let End::Ended(status) = recording.end
        && code == Some(status as i32)
    {
        eprintln!("Replayed {} operations of {}", recording.operations, file.display());
    }
    Ok(ExitCode::from(code.unwrap_or(1) as u8))
}

/// The exit status of a replayed program that stopped at the operation
/// `--until` names, as the runtime gives it.
const REACHED: i32 = 73;

/// Where the key of a recording's digests is: `FILE.key`.
pub fn key_file(recording: &Path) -> PathBuf {
    let mut name = recording.as_os_str().to_os_string();
    name.push(".key");
    PathBuf::from(name)
}

fn short(identity: &str) -> &str {
    identity.get(..12).unwrap_or(identity)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(out: &mut Vec<u8>, mut v: u64) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            out.push(if v == 0 { b } else { b | 0x80 });
            if v == 0 {
                break;
            }
        }
    }

    fn text(out: &mut Vec<u8>, t: &[u8]) {
        number(out, t.len() as u64);
        out.extend_from_slice(t);
    }

    fn operation(out: &mut Vec<u8>, kind: u8, payload: &[u8]) {
        out.push(kind);
        number(out, 0);
        number(out, 0);
        out.extend_from_slice(&[7; 8]);
        text(out, payload);
    }

    fn ordered(out: &mut Vec<u8>, kind: u8, fiber: u64, object: u64, value: u64) {
        out.push(kind);
        number(out, fiber);
        number(out, object);
        number(out, value);
    }

    fn header() -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&FORMAT.to_le_bytes());
        out.extend_from_slice(&STAGE.to_le_bytes());
        out.extend_from_slice(&[1; 40]);
        text(&mut out, b"abc123\npath /tmp/p\nrelease 1\n");
        text(&mut out, b"aarch64-apple-darwin");
        number(&mut out, 2);
        text(&mut out, b"prog");
        text(&mut out, b"--fast");
        out
    }

    #[test]
    fn a_recording_says_its_build_and_how_it_ended() {
        let mut bytes = header();
        operation(&mut bytes, 1, &[0; 8]);
        operation(&mut bytes, 2, &[0; 300]);
        operation(&mut bytes, ENDED, &3i64.to_le_bytes());
        let r = parse(&bytes).unwrap();
        assert_eq!(r.identity(), "abc123");
        assert_eq!(r.value("path"), Some("/tmp/p"));
        assert_eq!(r.value("release"), Some("1"));
        assert_eq!((r.operations, r.end), (2, End::Ended(3)));
    }

    #[test]
    fn ordered_operations_are_counted_with_the_inputs() {
        let mut bytes = header();
        ordered(&mut bytes, 0x40, 0, 1, 0);
        operation(&mut bytes, 1, &[0; 8]);
        ordered(&mut bytes, 0x50, 1, 300, 0);
        ordered(&mut bytes, 0x60, 1, 1, u64::MAX);
        ordered(&mut bytes, 0x41, 1, 0, 0);
        operation(&mut bytes, ENDED, &0i64.to_le_bytes());
        let r = parse(&bytes).unwrap();
        assert_eq!((r.operations, r.end), (5, End::Ended(0)));
    }

    #[test]
    fn a_mark_a_limit_and_a_cut_recording_are_told_apart() {
        let mut marked = header();
        operation(&mut marked, 1, &[0; 8]);
        operation(&mut marked, MARK, b"starting a fiber\n\tat main main.dovy:3");
        let r = parse(&marked).unwrap();
        assert_eq!((r.operations, r.end), (1, End::Mark("starting a fiber\n\tat main main.dovy:3".into())));

        let mut limited = header();
        operation(&mut limited, LIMIT, b"");
        assert_eq!(parse(&limited).unwrap().end, End::Limit);

        let mut cut = header();
        operation(&mut cut, 1, &[0; 8]);
        operation(&mut cut, 1, &[0; 8]);
        cut.truncate(cut.len() - 3);
        let r = parse(&cut).unwrap();
        assert_eq!((r.operations, r.end), (1, End::Cut));
    }

    #[test]
    fn what_is_no_recording_is_refused() {
        assert!(parse(b"hello").is_err());
        let mut newer = MAGIC.to_vec();
        newer.extend_from_slice(&FORMAT.to_le_bytes());
        newer.extend_from_slice(&(STAGE + 1).to_le_bytes());
        assert_eq!(parse(&newer).unwrap_err(), "was written by a newer dovy");
        assert_eq!(parse(&header()[..30]).unwrap_err(), "is cut in its header");
        let mut older = MAGIC.to_vec();
        older.extend_from_slice(&(FORMAT - 1).to_le_bytes());
        older.extend_from_slice(&STAGE.to_le_bytes());
        assert_eq!(parse(&older).unwrap_err(), "was written by an older dovy");
    }

    #[test]
    fn a_limit_is_bytes_or_a_number_with_a_unit() {
        assert_eq!(limit("4096"), Ok(4096));
        assert_eq!(limit("64K"), Ok(64 << 10));
        assert_eq!(limit("10m"), Ok(10 << 20));
        assert_eq!(limit("2G"), Ok(2 << 30));
        assert!(limit("0").is_err());
        assert!(limit("big").is_err());
    }
}
