// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The settings marked `@Hidden` in a recorded run (chapter 33.4): the
//! recording holds their digests only, wherever the configuration read
//! them, and `dovy replay --secrets FILE` gives them back.

use std::path::Path;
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
    c.args(words).current_dir(dir).env("NO_COLOR", "1").env("DOVY_VERIFY_MIR", "0").env_remove("RECORDED_VALUE");
    for (k, v) in env {
        c.env(k, v);
    }
    finish(c)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

const PROGRAM: &str = r#"import config

@Derive(Config)
value Settings(
    port: Int = 80,
    @Hidden token: String,
    @Hidden password: String,
    @Hidden pin: String,
    @Hidden words: List<String> = [],
    @Hidden local: String = "",
    url: String = "",
)

fun main() {
    let s = match config.load<Settings>(config.Sources(secrets = "secrets")) {
        Ok(s) -> s
        Err(e) -> {
            print("$e")
            return
        }
    }
    print("${s.port} ${s.token.reversed()} ${s.password.reversed()} ${s.pin.reversed()}")
    print("${s.words.count} ${s.words.join("").reversed()} ${s.local.reversed()} ${s.url.byteCount}")
}
"#;

/// What the program prints of them is not in the recording either: a line
/// printed is a digest.
const SECRETS: [&str; 6] = ["env-secret", "file-secret", "named-secret", "first-word", "second-word", "dev-secret"];

#[test]
fn a_recording_holds_no_hidden_setting() {
    let dir = std::env::temp_dir().join(format!("dovy-secrets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["config", "secrets", "given"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::write(dir.join("t.dovy"), PROGRAM).unwrap();
    std::fs::write(
        dir.join("config/app.toml"),
        "port = 8080\npin = \"${file:pin.txt}\"\nurl = \"http://me:${token}@host\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("pin.txt"), "named-secret\n").unwrap();
    std::fs::write(dir.join("secrets/password"), "file-secret\n").unwrap();
    std::fs::write(dir.join(".env"), "# mine\nAPP_LOCAL=dev-secret\n").unwrap();
    let env = [
        ("DOVY_PROFILE", "dev"),
        ("APP_TOKEN", "env-secret"),
        ("APP_WORDS_0", "first-word"),
        ("APP_WORDS_1", "second-word"),
    ];
    let first = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"], &env);
    let (out, err) = (text(&first.stdout), text(&first.stderr));
    assert!(first.status.success(), "{err}");
    assert!(err.contains("Recorded ") && !err.contains("which stops"), "the recording is whole: {err}");
    assert_eq!(out, "8080 terces-vne terces-elif terces-deman\n2 drow-dnocesdrow-tsrif terces-ved 25\n");
    let bytes = std::fs::read(dir.join("t.dovytrace")).unwrap();
    for s in SECRETS {
        assert!(!bytes.windows(s.len()).any(|w| w == s.as_bytes()), "the recording holds `{s}`");
    }

    // Nothing is read again: the values come from the file given. The
    // profile is of the build.
    let dev = [("DOVY_PROFILE", "dev")];
    for gone in ["pin.txt", "secrets/password", ".env", "config/app.toml"] {
        std::fs::remove_file(dir.join(gone)).unwrap();
    }
    let without = dovy(&dir, &["replay", "t.dovytrace"], &dev);
    let err = text(&without.stderr);
    assert_eq!(without.status.code(), Some(72), "{err}");
    assert!(
        err.contains("the recording does not hold the secret .env: give it to `dovy replay --secrets FILE`"),
        "{err}"
    );

    std::fs::write(dir.join("given/dev"), "# mine\nAPP_LOCAL=dev-secret\n").unwrap();
    let password = Path::new("secrets").join("password").display().to_string();
    let given = format!(
        ".env=@dev\nAPP_TOKEN=env-secret\n{password}=file-secret\npin.txt=named-secret\nAPP_WORDS_0=first-word\nAPP_WORDS_1=second-word\n"
    );
    std::fs::write(dir.join("given/all"), &given).unwrap();
    let again = dovy(&dir, &["replay", "t.dovytrace", "--secrets", "given/all"], &dev);
    assert!(again.status.success(), "{}", text(&again.stderr));
    assert_eq!(text(&again.stdout), out);

    std::fs::write(dir.join("given/all"), given.replace("=env-secret", "=another")).unwrap();
    let wrong = dovy(&dir, &["replay", "t.dovytrace", "--secrets", "given/all"], &dev);
    let err = text(&wrong.stderr);
    assert_eq!(wrong.status.code(), Some(72), "{err}");
    assert!(err.contains("the value `--secrets` gives for APP_TOKEN is not the one of the recorded run"), "{err}");
    let absent = dovy(&dir, &["replay", "t.dovytrace", "--secrets", "absent"], &dev);
    assert!(text(&absent.stderr).contains("`--secrets absent`: no such file"), "{}", text(&absent.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

const PARTS: &str = r#"import config

@Derive(Config)
@ConfigRoot("server")
value Server(port: Int = 80)

value Login(user: String, password: String)

value Wrapped(@Hidden text: String)

@Derive(Config)
@ConfigRoot("db")
value Database(@Hidden password: String, @Hidden login: Login, @Hidden keys: Map<String, String>, wrapped: Wrapped)

@Derive(Config)
value Pin(@Hidden pin: Int)

fun main() {
    print(config.load<Server>())
    print(config.load<Database>().ok() != null)
    print(config.explain<Database>().ok() ?? "refused")
    print(config.load<Pin>())
}
"#;

/// A type with no hidden setting reads the same sources first; a hidden
/// group, map or wrapped value hides what is in it; an error shows no
/// hidden value.
#[test]
fn a_hidden_setting_is_hidden_whatever_holds_it() {
    let dir = std::env::temp_dir().join(format!("dovy-secret-parts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("config")).unwrap();
    std::fs::write(dir.join("t.dovy"), PARTS).unwrap();
    std::fs::write(
        dir.join("config/app.toml"),
        "[db]\nwrapped = \"${env:FOUR}\"\n[db.login]\nuser = \"ana\"\npassword = \"${env:TWO}\"\n[db.keys]\na = \"${env:THREE}\"\n",
    )
    .unwrap();
    std::fs::write(dir.join(".env"), "APP_DB_PASSWORD=secret-one\n").unwrap();
    let env = [
        ("DOVY_PROFILE", "dev"),
        ("TWO", "secret-two"),
        ("THREE", "secret-three"),
        ("FOUR", "secret-four"),
        ("APP_PIN", "secret-five"),
    ];
    let run = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"], &env);
    let (out, err) = (text(&run.stdout), text(&run.stderr));
    assert!(run.status.success(), "{err}");
    assert!(out.contains("Ok(Server(port=80))\ntrue\n"), "{out}");
    assert!(out.contains("db.login.password = ****") && out.contains("db.wrapped = ****"), "{out}");
    assert!(out.contains("Err(env APP_PIN: the value is not a whole number)"), "{out}");
    let bytes = std::fs::read(dir.join("t.dovytrace")).unwrap();
    for s in ["secret-one", "secret-two", "secret-three", "secret-four", "secret-five"] {
        assert!(!out.contains(s), "the program shows `{s}`: {out}");
        assert!(!bytes.windows(s.len()).any(|w| w == s.as_bytes()), "the recording holds `{s}`");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
