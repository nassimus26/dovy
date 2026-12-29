// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The few HTTP requests publishing makes to a Maven repository: a file
//! read, if it is there, a file written, and a form sent.

/// How a request proves who sends it: `Authorization`'s value.
pub type Auth = Option<String>;

fn client() -> Result<reqwest::blocking::Client, String> {
    // A jar with the libraries of six systems takes longer than the 30
    // seconds a request has by default.
    reqwest::blocking::Client::builder().timeout(None).build().map_err(|e| format!("cannot make an HTTP client: {e}"))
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

/// Sends the file `name` to `url` with POST, as the field `field` of a form;
/// the answer's text. `boundary` is a text the file does not hold.
pub fn post_file(
    url: &str,
    field: &str,
    name: &str,
    body: &[u8],
    boundary: &str,
    auth: &Auth,
) -> Result<String, String> {
    let mut form = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    form.extend_from_slice(body);
    form.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let mut req =
        client()?.post(url).header("Content-Type", format!("multipart/form-data; boundary={boundary}")).body(form);
    if let Some(a) = auth {
        req = req.header("Authorization", a);
    }
    let resp = req.send().map_err(|e| format!("cannot send {name} to {url}: {e}"))?;
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "sending {name} to {url} answered {status}{}",
            if text.is_empty() { String::new() } else { format!(": {}", text.trim()) }
        ));
    }
    Ok(text)
}
