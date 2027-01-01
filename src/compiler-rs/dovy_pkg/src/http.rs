// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The few HTTP requests publishing makes to a Maven repository: a file
//! read, if it is there, and a file written.

/// How a request proves who sends it: `Authorization`'s value.
pub type Auth = Option<String>;

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder().build().map_err(|e| format!("cannot make an HTTP client: {e}"))
}

/// The body at `url`, or `None` when it is not there (404).
pub fn get_if_there(url: &str, auth: &Auth) -> Result<Option<Vec<u8>>, String> {
    let mut req = client()?.get(url);
    if let Some(a) = auth {
        req = req.header("Authorization", a);
    }
    let resp = req.send().map_err(|e| format!("cannot read {url}: {e}"))?;
    if resp.status().as_u16() == 404 {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("reading {url} answered {}", resp.status()));
    }
    resp.bytes().map(|b| Some(b.to_vec())).map_err(|e| format!("cannot read {url}: {e}"))
}

/// Writes `body` at `url` with PUT.
pub fn put(url: &str, body: Vec<u8>, auth: &Auth) -> Result<(), String> {
    let mut req = client()?.put(url).body(body);
    if let Some(a) = auth {
        req = req.header("Authorization", a);
    }
    let resp = req.send().map_err(|e| format!("cannot write {url}: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().unwrap_or_default();
        return Err(format!(
            "writing {url} answered {status}{}",
            if text.is_empty() { String::new() } else { format!(": {}", text.trim()) }
        ));
    }
    Ok(())
}
