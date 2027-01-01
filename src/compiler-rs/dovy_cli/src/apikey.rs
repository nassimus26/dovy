// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy security key new` (chapter 24.12): an API key as the `ApiKeys` of
//! the `security` package make them (`src/std/security/apikeys.dovy`), for the
//! first key of a program, or one made by hand. It prints the key, which is
//! shown once, and the record that the program stores.

use std::process::ExitCode;

use aws_lc_rs::digest;
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use clap::Subcommand;
use serde_json::Value;

use crate::Failure;

#[derive(Subcommand)]
pub enum SecurityAction {
    /// Work on API keys.
    Key {
        #[command(subcommand)]
        action: KeyAction,
    },
}

#[derive(Subcommand)]
pub enum KeyAction {
    /// Make an API key: print it, and the record that the program stores.
    New {
        /// Whose key it is: the id of the caller it stands for.
        #[arg(long)]
        owner: String,
        /// What the program's keys begin with (`ApiKeys.prefix`).
        #[arg(long, default_value = "key")]
        prefix: String,
        /// A scope of the key; several may be given.
        #[arg(long = "scope")]
        scopes: Vec<String>,
        /// A role of the key; several may be given.
        #[arg(long = "role")]
        roles: Vec<String>,
        /// How many days it lasts; for ever without it.
        #[arg(long)]
        days: Option<u32>,
    },
}

fn random(count: usize) -> Result<String, Failure> {
    let mut b = vec![0u8; count];
    SystemRandom::new().fill(&mut b).map_err(|_| Failure::from("no random bytes from the system".to_string()))?;
    Ok(hex(&b))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn run(action: SecurityAction) -> Result<ExitCode, Failure> {
    let SecurityAction::Key { action: KeyAction::New { owner, prefix, scopes, roles, days } } = action;
    if owner.is_empty() {
        return Err(Failure::from("an API key needs an owner".to_string()));
    }
    if prefix.is_empty() || prefix.contains(['_', ' ']) {
        return Err(Failure::from("an API key's prefix is a word without `_`".to_string()));
    }
    let (id, secret) = (random(8)?, random(32)?);
    let hash = hex(digest::digest(&digest::SHA256, format!("apikey:{id}:{secret}").as_bytes()).as_ref());
    let expires = match days {
        Some(d) => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            (now.as_nanos() as i64 + i64::from(d) * 86_400_000_000_000).to_string()
        }
        None => "null".into(),
    };
    let text = |s: &str| Value::from(s).to_string();
    let list = |of: &[String]| format!("[{}]", of.iter().map(|s| text(s)).collect::<Vec<_>>().join(","));
    println!("key     {prefix}_{id}_{secret}");
    println!(
        "record  {{\"id\":\"{id}\",\"owner\":{},\"hash\":\"{hash}\",\"scopes\":{},\"roles\":{},\"expires\":{expires}}}",
        text(&owner),
        list(&scopes),
        list(&roles)
    );
    eprintln!("Give the key to its owner now: it is not shown again. The program stores the record.");
    Ok(ExitCode::SUCCESS)
}
