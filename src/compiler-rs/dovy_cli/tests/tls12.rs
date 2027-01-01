// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The TLS 1.2 client of `src/std/net/tls` (chapter 17) against OpenSSL's
//! `s_server`, with every suite it implements, ECDSA and RSA keys, X25519
//! and P-256; and a server that speaks 1.3 too, which the client must
//! reach with 1.3. Without `openssl` on the path the test says so and
//! passes; the conformance test `run/tls.dovy` covers 1.3 between Dovy's
//! own client and server.

use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = r#"import net.tls.{TlsStream, TlsConfig, TrustStore}
import fs

fun main(args: List<String>): Result<Unit> {
    let roots = TrustStore.fromPem(fs.readText(args[0])?)
    let port = args[1].toInt() ?? 0
    let versions = if args[2] == "both" { ["TLS 1.3", "TLS 1.2"] } else { ["TLS 1.2"] }
    let conn = TlsStream.connect("localhost", port, TlsConfig(roots = roots, versions = versions))?
    let s = conn.session
    print("${s.version} ${s.cipherSuite.name} over ${s.group.name}, verified ${conn.verifiedChain != null}")
    conn.write("GET / HTTP/1.0\r\n\r\n".bytes())?
    let reply = conn.readAll()?
    print((reply.decodeUtf8() ?? "").split("\n")[0].trim())
    conn.close()
    return Ok(Unit)
}
"#;

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn openssl(dir: &Path, args: &[&str]) -> bool {
    Command::new("openssl")
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// `s_server` on a free port, once it accepts connections.
fn serve(dir: &Path, cert: &str, key: &str, extra: &[&str]) -> (Server, u16) {
    let port = free_port();
    let accept = port.to_string();
    let mut args = vec!["s_server", "-accept", &accept, "-cert", cert, "-key", key, "-www", "-quiet"];
    args.extend_from_slice(extra);
    let child = Command::new("openssl")
        .args(&args)
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(start.elapsed() < Duration::from_secs(20), "s_server did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    (Server(child), port)
}

#[test]
fn the_client_speaks_tls_1_2_with_openssl() {
    // OpenSSL's options are the same everywhere, but the runners of macOS
    // and Windows have LibreSSL or none: Linux runs it.
    if !cfg!(target_os = "linux") {
        eprintln!("skipped: run on Linux, whose openssl serves TLS 1.2");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let ec = [
        "req",
        "-x509",
        "-newkey",
        "ec",
        "-pkeyopt",
        "ec_paramgen_curve:P-256",
        "-nodes",
        "-keyout",
        "ec.key",
        "-out",
        "ec.pem",
        "-days",
        "2",
        "-subj",
        "/CN=localhost",
        "-addext",
        "subjectAltName=DNS:localhost",
        "-addext",
        "basicConstraints=critical,CA:TRUE",
    ];
    if !openssl(dir, &ec) {
        eprintln!("skipped: no openssl 3 on the path to serve TLS 1.2");
        return;
    }
    let rsa = [
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-keyout",
        "rsa.key",
        "-out",
        "rsa.pem",
        "-days",
        "2",
        "-subj",
        "/CN=localhost",
        "-addext",
        "subjectAltName=DNS:localhost",
        "-addext",
        "basicConstraints=critical,CA:TRUE",
    ];
    assert!(openssl(dir, &rsa));
    std::fs::write(dir.join("main.dovy"), PROGRAM).unwrap();
    let cases = [
        ("ec", "ECDHE-ECDSA-AES128-GCM-SHA256", "X25519", "TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256 over x25519"),
        ("ec", "ECDHE-ECDSA-AES256-GCM-SHA384", "P-256", "TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384 over secp256r1"),
        ("ec", "ECDHE-ECDSA-CHACHA20-POLY1305", "X25519", "TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256 over x25519"),
        ("rsa", "ECDHE-RSA-AES128-GCM-SHA256", "P-256", "TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256 over secp256r1"),
        ("rsa", "ECDHE-RSA-AES256-GCM-SHA384", "X25519", "TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384 over x25519"),
        ("rsa", "ECDHE-RSA-CHACHA20-POLY1305", "X25519", "TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256 over x25519"),
    ];
    for (kind, cipher, curve, want) in cases {
        let cert = format!("{kind}.pem");
        let key = format!("{kind}.key");
        let (_server, port) = serve(dir, &cert, &key, &["-tls1_2", "-cipher", cipher, "-curves", curve]);
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["run", "main.dovy", "--", &cert, &port.to_string(), "1.2"])
            .current_dir(dir)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{cipher}: {stdout}\n{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(stdout, format!("TLS 1.2 {want}, verified true\nHTTP/1.0 200 ok\n"), "{cipher}");
    }
    // A server that speaks 1.3 is reached with 1.3 when both are offered.
    let (_server, port) = serve(dir, "ec.pem", "ec.key", &[]);
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run", "main.dovy", "--", "ec.pem", &port.to_string(), "both"])
        .current_dir(dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.starts_with("TLS 1.3 "), "{stdout}");
    // A server that asks for a client certificate without requiring one,
    // as MySQL does with its own CA: the client answers with none, in 1.3
    // and in 1.2.
    for (extra, versions, want) in
        [(&["-verify", "1"][..], "both", "TLS 1.3 "), (&["-verify", "1", "-tls1_2"][..], "1.2", "TLS 1.2 ")]
    {
        let (_server, port) = serve(dir, "rsa.pem", "rsa.key", extra);
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["run", "main.dovy", "--", "rsa.pem", &port.to_string(), versions])
            .current_dir(dir)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{versions}: {stdout}\n{}", String::from_utf8_lossy(&out.stderr));
        assert!(stdout.starts_with(want), "{stdout}");
    }
}
