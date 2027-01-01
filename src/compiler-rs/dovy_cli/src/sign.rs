// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy sign` and `dovy verify` (chapter 18.12): a build's output, its
//! bill of materials and its provenance, signed together with ML-DSA-65
//! and Ed25519 side by side, so that the signature holds as long as either
//! algorithm does.
//!
//! What is signed is a short text naming each file and its SHA-256, so a
//! signature covers the three files without holding them. `<output>.sig`
//! keeps that list and the two signatures.
//!
//! Keys are text files: `dovy sign --new-key <file>` writes the private
//! key there and the public key to `<file>.pub`. A key held elsewhere, by
//! a signing service or a hardware token, is used through
//! `--key-command`: the command reads the text to sign on its standard
//! input and prints `ml-dsa-65 <signature>` and `ed25519 <signature>`, in
//! base64, one per line.

use std::path::{Path, PathBuf};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{
    ED25519, Ed25519KeyPair, KeyPair, ML_DSA_65, ML_DSA_65_SIGNING, PqdsaKeyPair, UnparsedPublicKey,
};
use serde_json::{Value, json};

use crate::sbom::beside;

const PRIVATE_HEADER: &str = "dovy signing key";
const PUBLIC_HEADER: &str = "dovy public key";
const MESSAGE_HEADER: &str = "dovy signature 1";

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64, with padding.
pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim().trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let v = ALPHABET.iter().position(|&a| a == c)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The fields of a key file: its first line, then `<algorithm> <base64>`.
fn fields(path: &Path) -> Result<(String, Vec<(String, Vec<u8>)>), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut lines = text.lines();
    let header = lines.next().unwrap_or("").trim().to_string();
    let mut out = Vec::new();
    for line in lines.filter(|l| !l.trim().is_empty()) {
        let (alg, data) = line
            .trim()
            .split_once(' ')
            .ok_or_else(|| format!("{}: `{line}` is not `<algorithm> <base64>`", path.display()))?;
        let bytes = unbase64(data).ok_or_else(|| format!("{}: the {alg} key is not valid base64", path.display()))?;
        out.push((alg.to_string(), bytes));
    }
    Ok((header, out))
}

fn field<'a>(fields: &'a [(String, Vec<u8>)], alg: &str, path: &Path) -> Result<&'a [u8], String> {
    fields
        .iter()
        .find(|(a, _)| a == alg)
        .map(|(_, b)| b.as_slice())
        .ok_or_else(|| format!("{} has no {alg} key", path.display()))
}

/// The two private keys.
struct Signer {
    ml_dsa: PqdsaKeyPair,
    ed25519: Ed25519KeyPair,
}

impl Signer {
    fn load(path: &Path) -> Result<Signer, String> {
        let (header, keys) = fields(path)?;
        if header != PRIVATE_HEADER {
            return Err(format!(
                "{} is not a dovy signing key; `dovy sign --new-key <file>` makes one",
                path.display()
            ));
        }
        let ml_dsa = PqdsaKeyPair::from_pkcs8(&ML_DSA_65_SIGNING, field(&keys, "ml-dsa-65", path)?)
            .map_err(|e| format!("{}: the ML-DSA-65 key is not valid: {e}", path.display()))?;
        let ed25519 = Ed25519KeyPair::from_pkcs8(field(&keys, "ed25519", path)?)
            .map_err(|e| format!("{}: the Ed25519 key is not valid: {e}", path.display()))?;
        Ok(Signer { ml_dsa, ed25519 })
    }

    fn sign(&self, message: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
        let mut sig = vec![0u8; ML_DSA_65_SIGNING.signature_len()];
        let n = self.ml_dsa.sign(message, &mut sig).map_err(|_| "ML-DSA-65 signing failed".to_string())?;
        sig.truncate(n);
        Ok((sig, self.ed25519.sign(message).as_ref().to_vec()))
    }

    fn public(&self) -> (Vec<u8>, Vec<u8>) {
        (self.ml_dsa.public_key().as_ref().to_vec(), self.ed25519.public_key().as_ref().to_vec())
    }
}

/// `dovy sign --new-key <file>`: a new key pair, the private key in
/// `<file>` and the public key in `<file>.pub`.
pub fn new_key(path: &Path) -> Result<String, String> {
    if path.exists() {
        return Err(format!("{} exists; a new key is never written over an old one", path.display()));
    }
    let rng = SystemRandom::new();
    let ml_dsa = PqdsaKeyPair::generate(&ML_DSA_65_SIGNING).map_err(|_| "cannot make an ML-DSA-65 key")?;
    let ml_dsa_pkcs8 = ml_dsa.to_pkcs8v1().map_err(|_| "cannot encode the ML-DSA-65 key")?;
    let ed = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| "cannot make an Ed25519 key")?;
    let private =
        format!("{PRIVATE_HEADER}\nml-dsa-65 {}\ned25519 {}\n", base64(ml_dsa_pkcs8.as_ref()), base64(ed.as_ref()));
    write_private(path, &private)?;
    let signer = Signer::load(path)?;
    let (pq, ed) = signer.public();
    let public_path = beside(path, "pub");
    let public = format!("{PUBLIC_HEADER}\nml-dsa-65 {}\ned25519 {}\n", base64(&pq), base64(&ed));
    std::fs::write(&public_path, public).map_err(|e| format!("cannot write {}: {e}", public_path.display()))?;
    Ok(format!("Wrote the private key to {} and the public key to {}", path.display(), public_path.display()))
}

#[cfg(unix)]
fn write_private(path: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    f.write_all(text.as_bytes()).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(not(unix))]
fn write_private(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The files signed with `output`: itself, then its bill of materials and
/// provenance when they are beside it.
fn signed_files(output: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut out = vec![("output", output.to_path_buf())];
    for (role, suffix) in [("sbom", "sbom.json"), ("provenance", "provenance.json")] {
        let p = beside(output, suffix);
        if p.is_file() {
            out.push((role, p));
        }
    }
    out
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// The text that is signed: each file's role, name and SHA-256.
fn message(entries: &[(String, String, String)]) -> String {
    let mut m = format!("{MESSAGE_HEADER}\n");
    for (role, name, hash) in entries {
        m.push_str(&format!("{role} {name} sha256:{hash}\n"));
    }
    m
}

/// Run `--key-command` with the text to sign on its standard input.
fn sign_with_command(command: &str, message: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
    use std::io::Write;
    let mut child = crate::toolchain::shell(command)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run the key command: {e}"))?;
    // A command that ends before it has read the text leaves a broken
    // pipe: its status says what went wrong, so it is waited for first.
    let written = child.stdin.take().ok_or("cannot write to the key command")?.write_all(message.as_bytes());
    let out = child.wait_with_output().map_err(|e| format!("the key command failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("the key command failed with {}", out.status));
    }
    if let Err(e) = written
        && e.kind() != std::io::ErrorKind::BrokenPipe
    {
        return Err(format!("cannot write to the key command: {e}"));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let get = |alg: &str| -> Result<Vec<u8>, String> {
        text.lines()
            .find_map(|l| l.trim().strip_prefix(alg).and_then(|r| r.strip_prefix(' ')))
            .and_then(unbase64)
            .ok_or_else(|| format!("the key command printed no `{alg} <base64>` line"))
    };
    Ok((get("ml-dsa-65")?, get("ed25519")?))
}

/// `dovy sign <output>`: write `<output>.sig`.
pub fn sign(output: &Path, key: Option<&Path>, command: Option<&str>) -> Result<String, String> {
    if !output.is_file() {
        return Err(format!("{} is not a file", output.display()));
    }
    let mut entries = Vec::new();
    for (role, path) in signed_files(output) {
        let data = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        entries.push((role.to_string(), file_name(&path), dovy_pkg::hex_digest(&data)));
    }
    let text = message(&entries);
    let (pq, ed) = match (key, command) {
        (Some(k), None) => Signer::load(k)?.sign(text.as_bytes())?,
        (None, Some(c)) => sign_with_command(c, &text)?,
        _ => return Err("`dovy sign` takes one of --key <file> and --key-command <command>".into()),
    };
    let files: Vec<Value> = entries.iter().map(|(r, n, h)| json!({ "role": r, "name": n, "sha256": h })).collect();
    let sig = json!({
        "format": MESSAGE_HEADER,
        "files": files,
        "signatures": { "ml-dsa-65": base64(&pq), "ed25519": base64(&ed) },
    });
    let path = beside(output, "sig");
    let body = serde_json::to_string_pretty(&sig).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&path, body).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    let names: Vec<&str> = entries.iter().map(|(_, n, _)| n.as_str()).collect();
    Ok(format!("Signed {} with ML-DSA-65 and Ed25519 in {}", names.join(", "), path.display()))
}

/// The public keys in `path`: a public key file, or a private one.
fn public_keys(path: &Path) -> Result<(Vec<u8>, Vec<u8>), String> {
    let (header, keys) = fields(path)?;
    match header.as_str() {
        PUBLIC_HEADER => Ok((field(&keys, "ml-dsa-65", path)?.to_vec(), field(&keys, "ed25519", path)?.to_vec())),
        PRIVATE_HEADER => Ok(Signer::load(path)?.public()),
        _ => Err(format!("{} is not a dovy key", path.display())),
    }
}

/// `dovy verify <output> --key <file>`: check `<output>.sig` against the
/// files beside it. Every signed file must be unchanged, a bill of
/// materials or provenance beside the output must be signed, and both
/// signatures must hold.
pub fn verify(output: &Path, key: &Path) -> Result<String, String> {
    let sig_path = beside(output, "sig");
    let text = std::fs::read_to_string(&sig_path).map_err(|_| {
        format!("{} has no signature ({}); `dovy sign` writes one", output.display(), sig_path.display())
    })?;
    let sig: Value =
        serde_json::from_str(&text).map_err(|e| format!("{} is not a signature: {e}", sig_path.display()))?;
    if sig["format"] != MESSAGE_HEADER {
        return Err(format!("{} is not a signature this dovy reads", sig_path.display()));
    }
    let dir = output.parent().unwrap_or(Path::new(""));
    let mut entries = Vec::new();
    for f in sig["files"].as_array().ok_or_else(|| format!("{} lists no files", sig_path.display()))? {
        let (Some(role), Some(name), Some(hash)) = (f["role"].as_str(), f["name"].as_str(), f["sha256"].as_str())
        else {
            return Err(format!("{} has a file without role, name or hash", sig_path.display()));
        };
        if name.contains('/') || name.contains('\\') || name == ".." {
            return Err(format!("{} names a file outside its directory: {name}", sig_path.display()));
        }
        let path = if role == "output" { output.to_path_buf() } else { dir.join(name) };
        let data = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let actual = dovy_pkg::hex_digest(&data);
        if actual != hash {
            return Err(format!("{} changed after it was signed", path.display()));
        }
        entries.push((role.to_string(), name.to_string(), hash.to_string()));
    }
    if entries.first().map(|e| e.0.as_str()) != Some("output") {
        return Err(format!("{} does not sign an output", sig_path.display()));
    }
    for (role, path) in signed_files(output) {
        if !entries.iter().any(|(r, n, _)| r == role && *n == file_name(&path)) {
            return Err(format!("{} is beside the output but not signed", path.display()));
        }
    }
    let message = message(&entries);
    let (pq_key, ed_key) = public_keys(key)?;
    let decode = |alg: &str| -> Result<Vec<u8>, String> {
        sig["signatures"][alg]
            .as_str()
            .and_then(unbase64)
            .ok_or_else(|| format!("{} has no {alg} signature", sig_path.display()))
    };
    UnparsedPublicKey::new(&ML_DSA_65, &pq_key)
        .verify(message.as_bytes(), &decode("ml-dsa-65")?)
        .map_err(|_| format!("the ML-DSA-65 signature of {} does not match the key", output.display()))?;
    UnparsedPublicKey::new(&ED25519, &ed_key)
        .verify(message.as_bytes(), &decode("ed25519")?)
        .map_err(|_| format!("the Ed25519 signature of {} does not match the key", output.display()))?;
    let names: Vec<&str> = entries.iter().map(|(_, n, _)| n.as_str()).collect();
    Ok(format!("Verified {}: ML-DSA-65 and Ed25519 signatures match", names.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips() {
        for n in 0..10 {
            let data: Vec<u8> = (0..n).map(|i| (i * 37 + 5) as u8).collect();
            assert_eq!(unbase64(&base64(&data)).unwrap(), data);
        }
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(b"fo"), "Zm8=");
    }

    #[test]
    fn sign_and_verify() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("key");
        new_key(&key).unwrap();
        let out = dir.path().join("app");
        std::fs::write(&out, b"program").unwrap();
        std::fs::write(beside(&out, "sbom.json"), b"{}").unwrap();
        sign(&out, Some(&key), None).unwrap();
        verify(&out, &beside(&key, "pub")).unwrap();
        // A changed bill of materials breaks it.
        std::fs::write(beside(&out, "sbom.json"), b"{ }").unwrap();
        assert!(verify(&out, &beside(&key, "pub")).unwrap_err().contains("changed"));
        std::fs::write(beside(&out, "sbom.json"), b"{}").unwrap();
        // So does an unsigned provenance beside it.
        std::fs::write(beside(&out, "provenance.json"), b"{}").unwrap();
        assert!(verify(&out, &beside(&key, "pub")).unwrap_err().contains("not signed"));
        std::fs::remove_file(beside(&out, "provenance.json")).unwrap();
        // And another key.
        let other = dir.path().join("other");
        new_key(&other).unwrap();
        assert!(verify(&out, &beside(&other, "pub")).unwrap_err().contains("does not match"));
    }
}
