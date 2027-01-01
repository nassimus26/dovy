// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A small client of PostgreSQL's protocol for `dovy db contracts`
//! (chapter 24.6): it connects without TLS, signs in with a password in
//! clear, MD5 or SCRAM-SHA-256, and runs simple queries whose values it
//! reads as text. It speaks to Dovy-DB's server and to PostgreSQL.

use std::io::{Read, Write};
use std::net::TcpStream;

use aws_lc_rs::{digest, hmac, pbkdf2, rand};

/// Where to connect: `postgresql://user[:password]@host[:port]/database`,
/// with `?sslmode=disable` or none.
pub struct Url {
    pub user: String,
    pub password: Option<String>,
    pub host: String,
    pub port: u16,
    pub database: String,
}

fn unpercent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(hex) = s.get(i + 1..i + 3)
            && let Ok(v) = u8::from_str_radix(hex, 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_url(url: &str) -> Result<Url, String> {
    let rest = url
        .strip_prefix("postgresql://")
        .or_else(|| url.strip_prefix("postgres://"))
        .ok_or_else(|| format!("`{url}` is not a postgresql:// URL"))?;
    let (rest, options) = rest.split_once('?').unwrap_or((rest, ""));
    // This client has no TLS: an address that asks for it is refused
    // before anything is sent, and so is a value it does not know.
    for mode in options.split('&').filter_map(|o| o.strip_prefix("sslmode=")) {
        if !["disable", "allow", "prefer"].contains(&mode) {
            return Err(format!(
                "`dovy db contracts` connects without TLS, so it cannot keep `sslmode={mode}`: reach the server through a tunnel, or on its own machine, with `sslmode=disable`"
            ));
        }
    }
    let (auth, place) = rest.rsplit_once('@').unwrap_or(("", rest));
    let (user, password) = match auth.split_once(':') {
        Some((u, p)) => (unpercent(u), Some(unpercent(p))),
        None => (unpercent(auth), None),
    };
    let (hostport, database) = place.split_once('/').unwrap_or((place, ""));
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse().map_err(|_| format!("`{p}` is not a port"))?),
        None => (hostport.to_string(), 5432),
    };
    let user = if user.is_empty() { "postgres".to_string() } else { user };
    let database = if database.is_empty() { user.clone() } else { unpercent(database) };
    Ok(Url { user, password, host, port, database })
}

pub struct Client {
    stream: TcpStream,
}

fn cstr(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

fn error_text(body: &[u8]) -> String {
    let mut message = String::new();
    let mut code = String::new();
    let mut i = 0;
    while i < body.len() && body[i] != 0 {
        let kind = body[i];
        let end = body[i + 1..].iter().position(|b| *b == 0).map(|p| i + 1 + p).unwrap_or(body.len());
        let text = String::from_utf8_lossy(&body[i + 1..end]).into_owned();
        match kind {
            b'M' => message = text,
            b'C' => code = text,
            _ => {}
        }
        i = end + 1;
    }
    if code.is_empty() { message } else { format!("{message} ({code})") }
}

fn hmac256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let k = hmac::Key::new(hmac::HMAC_SHA256, key);
    hmac::sign(&k, data).as_ref().to_vec()
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn unb64(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0;
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

fn md5_hex(data: &[u8]) -> String {
    // MD5 is not in AWS-LC's digest list here: a plain implementation.
    let mut s: [u32; 64] = [0; 64];
    let r: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14,
        20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6,
        10, 15, 21,
    ];
    for (i, k) in s.iter_mut().enumerate() {
        *k = ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32;
    }
    let mut h: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    let mut msg = data.to_vec();
    let bitlen = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bitlen.to_le_bytes());
    for block in msg.chunks(64) {
        let w: Vec<u32> = block.chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let (mut a, mut b, mut c, mut d) = (h[0], h[1], h[2], h[3]);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let t = d;
            d = c;
            c = b;
            b = b.wrapping_add(a.wrapping_add(f).wrapping_add(s[i]).wrapping_add(w[g]).rotate_left(r[i]));
            a = t;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
    }
    h.iter().flat_map(|x| x.to_le_bytes()).map(|b| format!("{b:02x}")).collect()
}

impl Client {
    pub fn connect(url: &Url, password: Option<&str>) -> Result<Client, String> {
        let stream = TcpStream::connect((url.host.as_str(), url.port))
            .map_err(|e| format!("cannot reach {}:{}: {e}", url.host, url.port))?;
        let mut c = Client { stream };
        let mut body = Vec::new();
        body.extend_from_slice(&196608u32.to_be_bytes());
        cstr(&mut body, "user");
        cstr(&mut body, &url.user);
        cstr(&mut body, "database");
        cstr(&mut body, &url.database);
        body.push(0);
        let mut first = ((body.len() + 4) as u32).to_be_bytes().to_vec();
        first.extend_from_slice(&body);
        c.stream.write_all(&first).map_err(|e| e.to_string())?;
        let password = password.map(str::to_string).or_else(|| url.password.clone());
        loop {
            let (kind, body) = c.message()?;
            match kind {
                b'R' => {
                    let code = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                    match code {
                        // Signed in; 12 carries the server's SCRAM signature.
                        0 | 12 => {}
                        3 => {
                            let p = password.clone().ok_or("the server asks for a password")?;
                            let mut out = Vec::new();
                            cstr(&mut out, &p);
                            c.send(b'p', &out)?;
                        }
                        5 => {
                            let p = password.clone().ok_or("the server asks for a password")?;
                            let inner = md5_hex(format!("{p}{}", url.user).as_bytes());
                            let mut salted = inner.into_bytes();
                            salted.extend_from_slice(&body[4..8]);
                            let mut out = Vec::new();
                            cstr(&mut out, &format!("md5{}", md5_hex(&salted)));
                            c.send(b'p', &out)?;
                        }
                        10 => {
                            let p = password.clone().ok_or("the server asks for a password")?;
                            c.scram(&p)?;
                        }
                        other => {
                            return Err(format!("the server asks for a sign-in this client does not speak ({other})"));
                        }
                    }
                }
                b'E' => return Err(error_text(&body)),
                b'Z' => return Ok(c),
                _ => {}
            }
        }
    }

    fn scram(&mut self, password: &str) -> Result<(), String> {
        let mut nonce_bytes = [0u8; 18];
        rand::fill(&mut nonce_bytes).map_err(|_| "no random bytes")?;
        let nonce = b64(&nonce_bytes);
        let client_first_bare = format!("n=,r={nonce}");
        let client_first = format!("n,,{client_first_bare}");
        let mut out = Vec::new();
        cstr(&mut out, "SCRAM-SHA-256");
        out.extend_from_slice(&(client_first.len() as u32).to_be_bytes());
        out.extend_from_slice(client_first.as_bytes());
        self.send(b'p', &out)?;
        let (kind, body) = self.message()?;
        if kind == b'E' {
            return Err(error_text(&body));
        }
        if kind != b'R' || body.len() < 4 || u32::from_be_bytes([body[0], body[1], body[2], body[3]]) != 11 {
            return Err("the server's SCRAM answer is not a challenge".into());
        }
        let server_first = String::from_utf8_lossy(&body[4..]).into_owned();
        let mut r = "";
        let mut s = "";
        let mut i = 4096u32;
        for part in server_first.split(',') {
            if let Some(v) = part.strip_prefix("r=") {
                r = v;
            } else if let Some(v) = part.strip_prefix("s=") {
                s = v;
            } else if let Some(v) = part.strip_prefix("i=") {
                i = v.parse().unwrap_or(4096);
            }
        }
        if !r.starts_with(&nonce) {
            return Err("the server's SCRAM nonce does not extend the client's".into());
        }
        let salt = unb64(s);
        let mut salted = [0u8; 32];
        let rounds = std::num::NonZeroU32::new(i).ok_or("zero SCRAM rounds")?;
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, rounds, &salt, password.as_bytes(), &mut salted);
        let client_key = hmac256(&salted, b"Client Key");
        let stored_key = digest::digest(&digest::SHA256, &client_key);
        let without_proof = format!("c=biws,r={r}");
        let auth_message = format!("{client_first_bare},{server_first},{without_proof}");
        let signature = hmac256(stored_key.as_ref(), auth_message.as_bytes());
        let proof: Vec<u8> = client_key.iter().zip(signature.iter()).map(|(a, b)| a ^ b).collect();
        let client_final = format!("{without_proof},p={}", b64(&proof));
        self.send(b'p', client_final.as_bytes())?;
        Ok(())
    }

    fn send(&mut self, kind: u8, body: &[u8]) -> Result<(), String> {
        let mut out = vec![kind];
        out.extend_from_slice(&((body.len() + 4) as u32).to_be_bytes());
        out.extend_from_slice(body);
        self.stream.write_all(&out).map_err(|e| e.to_string())
    }

    fn message(&mut self) -> Result<(u8, Vec<u8>), String> {
        let mut head = [0u8; 5];
        self.stream.read_exact(&mut head).map_err(|e| format!("the server closed the connection: {e}"))?;
        let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
        let mut body = vec![0u8; len.saturating_sub(4)];
        self.stream.read_exact(&mut body).map_err(|e| e.to_string())?;
        Ok((head[0], body))
    }

    /// The rows of `sql`, each value as text (None for null), with the
    /// columns' names.
    pub fn query(&mut self, sql: &str) -> Result<(Vec<String>, Vec<Vec<Option<String>>>), String> {
        let mut out = Vec::new();
        cstr(&mut out, sql);
        self.send(b'Q', &out)?;
        let mut names = Vec::new();
        let mut rows = Vec::new();
        let mut failed = None;
        loop {
            let (kind, body) = self.message()?;
            match kind {
                b'T' => {
                    let n = u16::from_be_bytes([body[0], body[1]]) as usize;
                    let mut at = 2;
                    for _ in 0..n {
                        let end = body[at..].iter().position(|b| *b == 0).unwrap_or(0) + at;
                        names.push(String::from_utf8_lossy(&body[at..end]).into_owned());
                        at = end + 1 + 18;
                    }
                }
                b'D' => {
                    let n = u16::from_be_bytes([body[0], body[1]]) as usize;
                    let mut at = 2;
                    let mut row = Vec::new();
                    for _ in 0..n {
                        let len = i32::from_be_bytes([body[at], body[at + 1], body[at + 2], body[at + 3]]);
                        at += 4;
                        if len < 0 {
                            row.push(None);
                        } else {
                            let len = len as usize;
                            row.push(Some(String::from_utf8_lossy(&body[at..at + len]).into_owned()));
                            at += len;
                        }
                    }
                    rows.push(row);
                }
                b'E' => failed = Some(error_text(&body)),
                b'Z' => break,
                _ => {}
            }
        }
        match failed {
            Some(e) => Err(e),
            None => Ok((names, rows)),
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.send(b'X', &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_md5_and_base64() {
        let u = parse_url("postgresql://bill%40x:p%3Aw@db.local:6543/accounts?sslmode=disable").unwrap();
        assert_eq!(
            (u.user.as_str(), u.password.as_deref(), u.host.as_str(), u.port, u.database.as_str()),
            ("bill@x", Some("p:w"), "db.local", 6543, "accounts")
        );
        let d = parse_url("postgres://h").unwrap();
        assert_eq!((d.user.as_str(), d.port, d.database.as_str()), ("postgres", 5432, "postgres"));
        for mode in ["require", "verify-ca", "verify-full", "REQUIRE"] {
            let refused =
                parse_url(&format!("postgres://ana:pw@h/shop?application_name=x&sslmode={mode}")).err().unwrap();
            assert!(refused.contains("without TLS") && !refused.contains("pw"), "{refused}");
        }
        assert!(parse_url("postgres://h/shop?sslmode=prefer").is_ok());
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"The quick brown fox jumps over the lazy dog"), "9e107d9d372bb6826bd81d3542a419d6");
        assert_eq!(b64(b"foobar"), "Zm9vYmFy");
        assert_eq!(unb64("Zm9vYg=="), b"foob");
    }
}
