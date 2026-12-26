// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@Switchable` and `[annotations]` (13.6): the configuration of the
//! program turns an annotation off or on by profile, when it is compiled.

use std::path::Path;
use std::process::Command;

const CONVENTIONS: &str = r#"@Switchable
pub annotation Loud on Function {
    comptime fun apply(target: FunctionDecl) = target.wrap { call ->
        print("before ${target.name}")
        call.proceed()
    }
}

@Switchable(default = false)
pub annotation Traced on Function {
    comptime fun apply(target: FunctionDecl) = target.wrap { call ->
        print("traced ${target.name}")
        call.proceed()
    }
}

pub annotation Fixed on Function {
    comptime fun apply(target: FunctionDecl) = target.wrap { call -> call.proceed() }
}
"#;

const MAIN: &str = r#"import conventions.{Loud, Traced, Fixed}

@Loud
@Traced
fun hello(name: String): String = "hello $name"

@Fixed
@Loud
fun bye(): String = "bye"

fun main() {
    print(hello("you"))
    print(bye())
}
"#;

fn dovy(dir: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env_remove("DOVY_PROFILE")
        .output()
        .expect("dovy runs");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

#[test]
fn the_configuration_switches_annotations_by_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let write = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("dovy.toml", "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n");
    write("src/conventions/conventions.dovy", CONVENTIONS);
    write("src/main.dovy", MAIN);

    // Each as its declaration says.
    let on = "before hello\nhello you\nbefore bye\nbye\n";
    assert_eq!(dovy(dir, &["run"]), (true, on.to_string()));

    // The profile's file; the name with or without the project's. The
    // program is built again though no source changed.
    write("config/app.dev.toml", "[annotations]\n\"conventions.Loud\" = false\n\"shop.conventions.Traced\" = true\n");
    assert_eq!(dovy(dir, &["run"]), (true, "traced hello\nhello you\nbye\n".to_string()));
    assert_eq!(dovy(dir, &["--profile", "prod", "run"]), (true, on.to_string()));

    // What is off is shown as off, with what turned it off.
    let (ok, text) = dovy(dir, &["explain", "wrappers", "src/main.dovy"]);
    assert!(ok, "{text}");
    assert_eq!(
        text,
        "hello: @Loud (off: config/app.dev.toml), @Traced\nbye: @Fixed, @Loud (off: config/app.dev.toml)\n"
    );

    // Only the author makes an annotation switchable, and a name that is
    // none is a mistake.
    write("config/app.toml", "[annotations]\n\"conventions.Fixed\" = false\nNope = true\n");
    let (ok, text) = dovy(dir, &["run"]);
    assert!(!ok);
    assert!(
        text.contains("config/app.toml: `[annotations]` cannot switch `@conventions.Fixed`: its declaration is not marked `@Switchable`"),
        "{text}"
    );
    assert!(text.contains("config/app.toml: `[annotations]` names `Nope`, which is not an annotation"), "{text}");
    write("config/app.toml", "[annotations]\n\"conventions.Loud\" = \"no\"\n");
    let (ok, text) = dovy(dir, &["run"]);
    assert!(!ok);
    assert!(text.contains("sets `conventions.Loud` to `true` or `false`"), "{text}");
}

const ORDERS: &str = r#"import conventions.{Loud, Traced, Data}

@Loud(except = ["health"])
@Traced(only = ["place"])
class Orders() {
    pub fun place(): Int = 1
    @Unwrapped(Loud) pub fun quote(): Int = 2
    pub fun health(): Bool = true
    fun hidden(): Int = 3
}

@Data
value Line(count: Int)

fun main() {
    print(Orders().place() + Line(1).count)
}
"#;

#[test]
fn explain_annotations_lists_what_acts_differently() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let write = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("dovy.toml", "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n");
    write("src/conventions/conventions.dovy", &format!("{CONVENTIONS}\npub annotation Data on Type\n"));
    write("src/main.dovy", ORDERS);
    write("config/app.toml", "[annotations]\n\"conventions.Traced\" = true\n");
    write("config/app.prod.toml", "[annotations]\n\"conventions.Loud\" = false\n");
    let (ok, text) = dovy(dir, &["explain", "annotations"]);
    assert!(ok, "{text}");
    let file = Path::new("src").join("conventions").join("conventions.dovy").display().to_string().replace('\\', "/");
    assert_eq!(
        text.replace('\\', "/"),
        format!(
            "in place of a standard annotation:\n  @Data of {file}: src/main.dovy\n\
             switches:\n  conventions.Loud: on by default, off in prod (config/app.prod.toml)\n  \
             conventions.Traced: off by default, on (config/app.toml)\n\
             left out:\n  Orders.quote: @Loud (`@Unwrapped`)\n  Orders.health: @Loud (`except`)\n  \
             Orders.quote: @Traced (`only`)\n  Orders.health: @Traced (`only`)\n"
        )
    );
}
