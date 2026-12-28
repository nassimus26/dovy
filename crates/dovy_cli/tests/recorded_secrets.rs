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
    // A file by the name the program read it under, which has `/` on every
    // system.
    let given = ".env=@dev\nAPP_TOKEN=env-secret\nsecrets/password=file-secret\npin.txt=named-secret\nAPP_WORDS_0=first-word\nAPP_WORDS_1=second-word\n";
    std::fs::write(dir.join("given/all"), given).unwrap();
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
    for mode in
        [&["run", "--record", "t.dovytrace", "t.dovy"][..], &["run", "--release", "--record", "t.dovytrace", "t.dovy"]]
    {
        let run = dovy(&dir, mode, &env);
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
    }
    let _ = std::fs::remove_dir_all(&dir);
}

const HELD: &str = r#"import config

value Pool(url: String, @Hidden password: String)

value Tree(name: String, kids: List<Tree> = [])

enum Store {
    Local
    Remote(host: String, at: Pool)
}

value Login(user: String, password: String)

@Derive(Config)
value Settings(
    @Hidden token: String,
    @Hidden login: Login,
    pools: Map<String, Pool>,
    all: List<Pool>,
    url: String,
    both: String,
    tree: Tree,
    store: Store = Store.Local,
)

@Derive(Config)
@ConfigRoot("bad")
value Bad(@Hidden key: String)

fun main() {
    match config.load<Settings>() {
        Ok(s) -> print("${s.url.byteCount} ${s.both.byteCount} ${s.pools["main"]?.password?.byteCount ?? 0}")
        Err(e) -> print(e)
    }
    print(config.explain<Settings>().ok() ?? "refused")
    print(config.load<Bad>())
}
"#;

const HELD_CONFIG: &str = r#"url = "http://me:${token}@host"
token = "${env:TOKEN}"
both = "x-${env:TOKEN}"
all = [{ url = "a", password = "${env:LISTED}" }]

[login]
user = "ana"
password = "in the file"

[pools.main]
url = "b"
password = "${env:MAPPED}"

[tree]
name = "root"
kids = [{ name = "k", kids = [{ name = "kk" }] }]
"#;

const HELD_BY_A_VARIANT: &str = r#"[store.Remote]
host = "h"
at = { url = "c", password = "${env:STORED}" }
"#;

/// The hidden fields of values held in a map, a list or a variant, and the
/// settings made of a hidden one, are hidden, and nothing else is; the
/// error of a placeholder quotes no hidden value.
#[test]
fn what_holds_or_repeats_a_hidden_setting_is_masked() {
    let dir = std::env::temp_dir().join(format!("dovy-secret-held-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("config")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("dovy.toml"), "[package]\nname = \"held\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(dir.join("src/main.dovy"), HELD).unwrap();
    std::fs::write(dir.join("config/app.toml"), HELD_CONFIG).unwrap();
    std::fs::write(dir.join("more.toml"), HELD_BY_A_VARIANT).unwrap();
    let env = [
        ("DOVY_CONFIG", "more.toml"),
        ("TOKEN", "secret-token"),
        ("LISTED", "secret-listed"),
        ("MAPPED", "secret-mapped"),
        ("STORED", "secret-stored"),
        ("APP_BAD_KEY", "secret-start${secret-end}"),
    ];
    for release in [false, true] {
        let mut words = vec!["run", "--record", "t.dovytrace"];
        if release {
            words.push("--release");
        }
        let run = dovy(&dir, &words, &env);
        let (out, err) = (text(&run.stdout), text(&run.stderr));
        assert!(run.status.success(), "{err}");
        for line in [
            "27 14 13",
            r#"pools = {"main":{"url":"b","password":"****"}}  (config/app.toml)"#,
            r#"all = [{"url":"a","password":"****"}]  (config/app.toml)"#,
            "login.password = ****  (config/app.toml)",
            "url = ****  (config/app.toml)",
            "both = ****  (config/app.toml)",
            r#"tree.kids = [{"name":"k","kids":[{"name":"kk","kids":[]}]}]  (config/app.toml)"#,
            r#"store = {"Remote":{"host":"h","at":{"url":"c","password":"****"}}}  (more.toml)"#,
            "Err(bad.key: a `${...}` in the value cannot be resolved (from env APP_BAD_KEY))",
        ] {
            assert!(out.lines().any(|l| l == line), "no line `{line}` in\n{out}\n{err}");
        }
        let bytes = std::fs::read(dir.join("t.dovytrace")).unwrap();
        for s in ["secret-token", "secret-listed", "secret-mapped", "secret-stored", "secret-start", "secret-end"] {
            assert!(!out.contains(s), "the program shows `{s}`: {out}");
            assert!(!bytes.windows(s.len()).any(|w| w == s.as_bytes()), "the recording holds `{s}`");
        }
    }
    // A secret of a hidden group written in the file.
    let check = dovy(&dir, &["check"], &[]);
    let said = text(&check.stdout) + &text(&check.stderr);
    assert!(said.contains("`login.password` is a secret (`@Hidden`), written here in plain text"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

const OPTIONS: &str = r#"import config

value Wrapped(@Hidden text: String)

value Pool(url: String, @Hidden password: String)

@Derive(Config)
@ConfigRoot("login")
value Login(
    user: String,
    @Hidden password: String,
    @Hidden pinCode: Int,
    @Hidden @Name("api-key") key: String,
    @Hidden @Renamed("login.old.token") token: String,
    @Hidden words: List<String>,
    wrapped: Wrapped,
    pools: List<Pool>,
    port: Int = 80,
    @Renamed("login.past.limit") limit: Int = 1,
)

fun main(args: List<String>) {
    print(args)
    print(config.explain<Login>())
    match config.load<Login>() {
        Ok(s) -> print("${s.password.reversed()} ${s.key.reversed()} ${s.token.reversed()} ${s.words} ${s.pools.count}")
        Err(e) -> print(e)
    }
}
"#;

/// The options that give hidden settings are not in the recording, however
/// they are written, and the program's own arguments are whole in a replay.
#[test]
fn a_recording_holds_no_hidden_option() {
    let dir = std::env::temp_dir().join(format!("dovy-hidden-options-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), OPTIONS).unwrap();
    let given = [
        "--login.password=secret-one",
        "--Login.Pin_Code",
        "7700123",
        "--login.api-key",
        "secret-three",
        "--login.old.token=secret=four",
        "--login.words=secret-five,b",
        "--login.wrapped=secret-six",
        r#"--login.pools=[{"url":"u","password":"secret-seven"}]"#,
        // Not the program's to read, and given twice.
        "--other.password=secret-eight",
        "--other.password=secret-nine",
    ];
    let secrets = ["secret-", "7700123", "secret=four"];
    let plain = ["--login.user=ana", "--login.port", "8080", "--login.past.limit=4", "file.txt"];
    let file: String = given
        .iter()
        .filter(|a| **a != "--Login.Pin_Code" && **a != "--login.api-key")
        .map(|a| match *a {
            "7700123" => "--Login.Pin_Code=7700123\n".to_string(),
            "secret-three" => "--login.api-key=secret-three\n".to_string(),
            a => format!("{a}\n"),
        })
        .collect();
    std::fs::write(dir.join("mine"), file).unwrap();
    for mode in [&["run"][..], &["run", "--release"]] {
        let words = [mode, &["--record", "t.dovytrace", "t.dovy", "--"], &plain, &given].concat();
        let first = dovy(&dir, &words, &[]);
        let (out, err) = (text(&first.stdout), text(&first.stderr));
        assert!(first.status.success(), "{err}");
        assert!(out.contains("eno-terces eerht-terces ruof=terces"), "{out}\n{err}");
        assert!(out.contains("login.password = ****") && out.contains("login.wrapped = ****"), "{out}");
        let bytes = std::fs::read(dir.join("t.dovytrace")).unwrap();
        let holds = |s: &str| bytes.windows(s.len()).any(|w| w == s.as_bytes());
        for s in secrets {
            assert!(!holds(s), "the recording holds `{s}`");
        }
        for s in plain {
            assert!(holds(s), "the recording does not hold `{s}`");
        }

        let without = dovy(&dir, &["replay", "t.dovytrace"], &[]);
        let err = text(&without.stderr);
        assert_eq!(without.status.code(), Some(72), "{err}");
        assert!(err.contains("the recording does not hold the secret --login.password: give it"), "{err}");
        let again = dovy(&dir, &["replay", "t.dovytrace", "--secrets", "mine"], &[]);
        assert!(again.status.success(), "{}", text(&again.stderr));
        assert_eq!(text(&again.stdout), out);
    }

    // An option that is refused: no message shows its value.
    let wrong = ["run", "--record", "t.dovytrace", "t.dovy", "--", "--login.user=ana", "--login.pinCode=secret-ten"];
    let run = dovy(&dir, &wrong, &[]);
    let said = text(&run.stdout).lines().skip(1).collect::<String>() + &text(&run.stderr);
    assert!(said.contains("the value is not a whole number"), "{said}");
    assert!(!said.contains("secret-ten"), "{said}");
    let bytes = std::fs::read(dir.join("t.dovytrace")).unwrap();
    assert!(!bytes.windows(10).any(|w| w == b"secret-ten"), "the recording holds `secret-ten`");

    // Options that the configuration refuses: a misspelled key, an index,
    // a map's key, the root itself, and a value after a space too many.
    let refused = [
        "--login.pasword=secret-a",
        "--login.pasword",
        "secret-b",
        r#"--login.pools.0={"url":"u","password":"secret-c"}"#,
        r#"--login.byName.main={"url":"u","password":"secret-d"}"#,
        r#"--login={"password":"secret-e"}"#,
        "--login.password=",
        "secret-f",
    ];
    let mine = "--login.pasword=secret-a\n--login.pasword=secret-b\n--login.password=secret-f\n".to_string()
        + &refused[3..6].join("\n");
    std::fs::write(dir.join("mine"), mine).unwrap();
    for mode in [&["run"][..], &["run", "--release"]] {
        let words = [mode, &["--record", "t.dovytrace", "t.dovy", "--"], &plain, &refused, &["--", "last"]].concat();
        let run = dovy(&dir, &words, &[]);
        let out = text(&run.stdout);
        assert!(out.contains("--login.pasword: no setting has this name"), "{out}{}", text(&run.stderr));
        let bytes = std::fs::read(dir.join("t.dovytrace")).unwrap();
        let holds = |s: &str| bytes.windows(s.len()).any(|w| w == s.as_bytes());
        assert!(!holds("secret-"), "the recording holds a refused option's value");
        for s in plain.iter().chain(&["last"]) {
            assert!(holds(s), "the recording does not hold `{s}`");
        }
        let again = dovy(&dir, &["replay", "t.dovytrace", "--secrets", "mine"], &[]);
        assert!(again.status.success(), "{}", text(&again.stderr));
        assert_eq!(text(&again.stdout), out);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
