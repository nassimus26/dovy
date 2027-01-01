// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The cryptography a program can use, for its bill of materials (chapter
//! 18.12): CycloneDX's cryptographic assets, so a review can find every
//! algorithm a quantum computer breaks, every legacy one, and where TLS is.
//!
//! The `crypto` package names each algorithm by a string it passes to the
//! runtime, and each `tls` handshake does the same. An algorithm is listed
//! when its name is a string of code the program reaches in those
//! packages: the program can use it. Choosing by an enum's value reaches
//! every name of the enum, so the list is what the program can use, which
//! may be more than what it does use, never less.

use std::collections::BTreeSet;

use serde_json::{Value, json};

/// An algorithm as the bill lists it.
struct Algorithm {
    /// The name `crypto` gives the runtime.
    key: &'static str,
    /// The name in the bill.
    name: &'static str,
    /// CycloneDX's primitive.
    primitive: &'static str,
    oid: &'static str,
    /// Bits of classical security.
    classical: u32,
    /// NIST's quantum security category, 0 when a quantum computer breaks
    /// it.
    quantum: u32,
    functions: &'static [&'static str],
}

const fn a(
    key: &'static str,
    name: &'static str,
    primitive: &'static str,
    oid: &'static str,
    classical: u32,
    quantum: u32,
    functions: &'static [&'static str],
) -> Algorithm {
    Algorithm { key, name, primitive, oid, classical, quantum, functions }
}

const ALGORITHMS: &[Algorithm] = &[
    a("sha256", "SHA-256", "hash", "2.16.840.1.101.3.4.2.1", 128, 2, &["digest"]),
    a("sha384", "SHA-384", "hash", "2.16.840.1.101.3.4.2.2", 192, 4, &["digest"]),
    a("sha512", "SHA-512", "hash", "2.16.840.1.101.3.4.2.3", 256, 5, &["digest"]),
    a("sha3-256", "SHA3-256", "hash", "2.16.840.1.101.3.4.2.8", 128, 2, &["digest"]),
    a("sha3-512", "SHA3-512", "hash", "2.16.840.1.101.3.4.2.10", 256, 5, &["digest"]),
    a("sha1", "SHA-1", "hash", "1.3.14.3.2.26", 63, 0, &["digest"]),
    a("md5", "MD5", "hash", "1.2.840.113549.2.5", 18, 0, &["digest"]),
    a("aes-128-gcm", "AES-128-GCM", "ae", "2.16.840.1.101.3.4.1.6", 128, 1, &["encrypt", "decrypt"]),
    a("aes-256-gcm", "AES-256-GCM", "ae", "2.16.840.1.101.3.4.1.46", 256, 5, &["encrypt", "decrypt"]),
    a("chacha20-poly1305", "ChaCha20-Poly1305", "ae", "1.2.840.113549.1.9.16.3.18", 256, 5, &["encrypt", "decrypt"]),
    a("aes-128-cbc", "AES-128-CBC", "block-cipher", "2.16.840.1.101.3.4.1.2", 128, 1, &["encrypt", "decrypt"]),
    a("aes-192-cbc", "AES-192-CBC", "block-cipher", "2.16.840.1.101.3.4.1.22", 192, 3, &["encrypt", "decrypt"]),
    a("aes-256-cbc", "AES-256-CBC", "block-cipher", "2.16.840.1.101.3.4.1.42", 256, 5, &["encrypt", "decrypt"]),
    // QUIC's header protection: one block of AES, or the ChaCha20 stream.
    a("aes-128", "AES-128-ECB", "block-cipher", "2.16.840.1.101.3.4.1.1", 128, 1, &["encrypt"]),
    a("aes-256", "AES-256-ECB", "block-cipher", "2.16.840.1.101.3.4.1.41", 256, 5, &["encrypt"]),
    a("chacha20", "ChaCha20", "stream-cipher", "", 256, 5, &["encrypt"]),
    a("des-ede3-cbc", "3DES-CBC", "block-cipher", "1.2.840.113549.3.7", 112, 0, &["encrypt", "decrypt"]),
    a("x25519", "X25519", "key-agree", "1.3.101.110", 128, 0, &["keygen", "keyderive"]),
    a("p-256", "ECDH-P-256", "key-agree", "1.2.840.10045.3.1.7", 128, 0, &["keygen", "keyderive"]),
    a("ml-kem-768", "ML-KEM-768", "kem", "2.16.840.1.101.3.4.4.2", 192, 3, &["keygen", "encapsulate", "decapsulate"]),
    a("ml-kem-1024", "ML-KEM-1024", "kem", "2.16.840.1.101.3.4.4.3", 256, 5, &["keygen", "encapsulate", "decapsulate"]),
    a("ed25519", "Ed25519", "signature", "1.3.101.112", 128, 0, &["sign", "verify"]),
    a("ml-dsa-65", "ML-DSA-65", "signature", "2.16.840.1.101.3.4.3.18", 192, 3, &["keygen", "sign", "verify"]),
    a("ecdsa-sha256", "ECDSA-SHA-256", "signature", "1.2.840.10045.4.3.2", 128, 0, &["sign", "verify"]),
    a("ecdsa-sha384", "ECDSA-SHA-384", "signature", "1.2.840.10045.4.3.3", 192, 0, &["sign", "verify"]),
    a("ecdsa-sha512", "ECDSA-SHA-512", "signature", "1.2.840.10045.4.3.4", 256, 0, &["sign", "verify"]),
    a("rsa-pss-sha256", "RSASSA-PSS-SHA-256", "signature", "1.2.840.113549.1.1.10", 112, 0, &["sign", "verify"]),
    a("rsa-pss-sha384", "RSASSA-PSS-SHA-384", "signature", "1.2.840.113549.1.1.10", 112, 0, &["sign", "verify"]),
    a("rsa-pss-sha512", "RSASSA-PSS-SHA-512", "signature", "1.2.840.113549.1.1.10", 112, 0, &["sign", "verify"]),
    a(
        "rsa-pkcs1-sha256",
        "RSASSA-PKCS1-v1_5-SHA-256",
        "signature",
        "1.2.840.113549.1.1.11",
        112,
        0,
        &["sign", "verify"],
    ),
    a(
        "rsa-pkcs1-sha384",
        "RSASSA-PKCS1-v1_5-SHA-384",
        "signature",
        "1.2.840.113549.1.1.12",
        112,
        0,
        &["sign", "verify"],
    ),
    a(
        "rsa-pkcs1-sha512",
        "RSASSA-PKCS1-v1_5-SHA-512",
        "signature",
        "1.2.840.113549.1.1.13",
        112,
        0,
        &["sign", "verify"],
    ),
    a("rsa-oaep-sha1", "RSAES-OAEP-SHA-1", "pke", "1.2.840.113549.1.1.7", 112, 0, &["encrypt", "decrypt"]),
    a("rsa-oaep-sha256", "RSAES-OAEP-SHA-256", "pke", "1.2.840.113549.1.1.7", 112, 0, &["encrypt", "decrypt"]),
];

/// What the program reaches of `crypto` and `tls`: the strings of their
/// code and the names of their functions.
struct Reached {
    strings: BTreeSet<String>,
    functions: BTreeSet<String>,
    tls: bool,
}

fn reached(program: &dovy_mir::Program, packages: &[String]) -> Reached {
    let mut out = Reached { strings: BTreeSet::new(), functions: BTreeSet::new(), tls: false };
    let reach = dovy_mir::reach::reach(program);
    for f in reach.parent.keys() {
        let func = &program.functions[f.0 as usize];
        let Some(package) = packages.get(func.loc.file as usize) else { continue };
        let crypto = package == "std.crypto" || package.starts_with("std.crypto.");
        let tls = package == "std.net.tls" || package.starts_with("std.net.tls.");
        if !crypto && !tls {
            continue;
        }
        out.tls |= tls;
        out.functions.insert(func.name.rsplit('.').next().unwrap_or(&func.name).to_string());
        for block in &func.blocks {
            for s in &block.stmts {
                visit(&s.kind, &mut |o| {
                    if let dovy_mir::Operand::Const(dovy_mir::Const::DataAt(d, _)) = o
                        && let Some(bytes) = program.data.get(d.0 as usize)
                        && bytes.len() > 16
                        && let Ok(text) = std::str::from_utf8(&bytes[16..])
                    {
                        out.strings.insert(text.to_string());
                    }
                    if let dovy_mir::Operand::Const(dovy_mir::Const::Int(word, dovy_mir::MTy::Ptr)) = o
                        && let Some(text) = short_text(*word)
                    {
                        out.strings.insert(text);
                    }
                });
            }
        }
    }
    out
}

/// The text of up to 7 bytes that `word` holds, as the string's own word
/// (chapter 2.3) of a literal such as `"sha256"`; `None` when it holds none.
fn short_text(word: i64) -> Option<String> {
    let [1, bytes @ ..] = word.to_le_bytes() else { return None };
    let len = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    if len == 0 || bytes[len..].iter().any(|b| *b != 0) {
        return None;
    }
    String::from_utf8(bytes[..len].to_vec()).ok()
}

/// Every operand of a statement.
fn visit(s: &dovy_mir::Stmt, f: &mut impl FnMut(&dovy_mir::Operand)) {
    use dovy_mir::{Rvalue, Stmt};
    match s {
        Stmt::Assign(_, r) => match r {
            Rvalue::Use(o) => f(o),
            Rvalue::Bin(_, _, a, b, _) => {
                f(a);
                f(b);
            }
            _ => {}
        },
        Stmt::Call { args, .. } => args.iter().for_each(f),
        _ => {}
    }
}

/// The cryptographic assets of the program, as CycloneDX components, with
/// their references.
pub fn assets(program: &dovy_mir::Program, packages: &[String]) -> Vec<Value> {
    let r = reached(program, packages);
    let mut out = Vec::new();
    let uses = |names: &[&str]| names.iter().any(|n| r.functions.contains(*n));
    for alg in ALGORITHMS {
        // `cbc` builds `aes-256-cbc-decrypt` from the cipher's name.
        let found = r.strings.contains(alg.key)
            || (alg.primitive == "block-cipher"
                && uses(&["cbcDecrypt", "cbcEncrypt", "cbc"])
                && r.strings.iter().any(|s| s == alg.key));
        if !found {
            continue;
        }
        out.push(component(alg.name, alg.primitive, alg.oid, alg.classical, alg.quantum, alg.functions));
        // A hash is also the base of the MACs and key derivations reached.
        if alg.primitive == "hash" {
            for (op, label, primitive, fs) in [
                (&["hmac", "hmacSha1"][..], "HMAC", "mac", &["tag"][..]),
                (&["hkdfExtract", "hkdfExpand"][..], "HKDF", "kdf", &["keyderive"][..]),
                (&["pbkdf2"][..], "PBKDF2-HMAC", "kdf", &["keyderive"][..]),
            ] {
                if uses(op) {
                    let name: &'static str = Box::leak(format!("{label}-{}", alg.name).into_boxed_str());
                    out.push(component(name, primitive, "", alg.classical, alg.quantum, fs));
                }
            }
        }
    }
    if r.tls {
        out.push(json!({
            "type": "cryptographic-asset",
            "bom-ref": "crypto-TLS-1.3",
            "name": "TLS 1.3",
            "cryptoProperties": {
                "assetType": "protocol",
                "protocolProperties": { "type": "tls", "version": "1.3" },
                "oid": ""
            }
        }));
    }
    out
}

fn component(name: &str, primitive: &str, oid: &str, classical: u32, quantum: u32, functions: &[&str]) -> Value {
    let mut props = json!({
        "assetType": "algorithm",
        "algorithmProperties": {
            "primitive": primitive,
            "executionEnvironment": "software-plain-ram",
            "implementationPlatform": "generic",
            "cryptoFunctions": functions,
            "classicalSecurityLevel": classical,
            "nistQuantumSecurityLevel": quantum,
        },
    });
    if !oid.is_empty() {
        props["oid"] = json!(oid);
    }
    json!({
        "type": "cryptographic-asset",
        "bom-ref": format!("crypto-{name}"),
        "name": name,
        "cryptoProperties": props,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_of_crypto_is_known() {
        let source = include_str!("../../../std/crypto/crypto.dovy");
        for line in source.lines() {
            let t = line.trim();
            let Some((variant, name)) = t.split_once(" -> \"") else { continue };
            if !["Hash.", "Aead.", "MlKem.", "SignatureAlgorithm.", "RsaOaep."].iter().any(|p| variant.starts_with(p)) {
                continue;
            }
            let name = name.trim_end_matches('"');
            assert!(ALGORITHMS.iter().any(|a| a.key == name), "`{name}` of {variant} is not in the bill's table");
        }
    }
}
