// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Java libraries, `[lib] type = "java"` (chapter 15.5): the C library of
//! 15.2, whose exports are generated wrappers taking and giving one buffer
//! (the format of `std/javalib`), and a jar of generated Java classes that
//! call them through the Foreign Function and Memory API, with the native
//! library inside, and its `pom.xml`.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::project::Unit;

/// A type as an exported signature writes it.
#[derive(Debug, Clone, PartialEq)]
enum Ty {
    /// A number, `Bool` or `Char`, by its Dovy name.
    Prim(&'static str),
    Str,
    Bytes,
    Nullable(Box<Ty>),
    List(Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    /// An exported value.
    Value(String),
    /// An exported enum without payloads.
    Enum(String),
    /// An exported `shared class`: a handle Java holds in an
    /// `AutoCloseable` object.
    Class(String),
    /// A list of numbers as Java's primitive array, in the array form of
    /// a function; the same wire as the `List`.
    Array(&'static str),
    /// A function Java passes as a callback, as a parameter only: its
    /// parameters, its result and the name of its Java interface.
    Fn(Vec<Ty>, Box<Ty>, String),
    /// `Bytes` as Java's `ByteBuffer`, in the buffer form of a function: a
    /// direct buffer is read in place; the same wire as `Bytes`.
    Buffer,
    Unit,
}

const PRIMS: [&str; 14] =
    ["Int", "i64", "u64", "i32", "u32", "i16", "u16", "i8", "u8", "f64", "f32", "Bool", "Char", "c.Int"];

impl Ty {
    /// The Dovy type.
    fn dovy(&self) -> String {
        match self {
            Ty::Prim(p) => p.to_string(),
            Ty::Str => "String".into(),
            Ty::Bytes | Ty::Buffer => "Bytes".into(),
            Ty::Nullable(t) => format!("{}?", t.dovy()),
            Ty::List(t) => format!("List<{}>", t.dovy()),
            Ty::Map(k, v) => format!("Map<{}, {}>", k.dovy(), v.dovy()),
            Ty::Value(n) | Ty::Enum(n) | Ty::Class(n) => n.clone(),
            Ty::Array(p) => format!("List<{p}>"),
            Ty::Fn(a, r, _) => format!("({}) -> {}", a.iter().map(Ty::dovy).collect::<Vec<_>>().join(", "), r.dovy()),
            Ty::Unit => "Unit".into(),
        }
    }

    /// The name of the helpers that read and write it.
    fn mangle(&self) -> String {
        match self {
            Ty::Prim(p) => p.replace('.', "_"),
            Ty::Str => "String".into(),
            Ty::Bytes | Ty::Buffer => "Bytes".into(),
            Ty::Nullable(t) => format!("N{}", t.mangle()),
            Ty::List(t) => format!("L{}", t.mangle()),
            Ty::Map(k, v) => format!("M{}_{}", k.mangle(), v.mangle()),
            Ty::Value(n) => format!("V{n}"),
            Ty::Enum(n) => format!("E{n}"),
            Ty::Class(n) => format!("C{n}"),
            Ty::Array(p) => format!("A{p}"),
            Ty::Fn(a, r, _) => {
                format!("F{}_{}_R{}", a.len(), a.iter().map(Ty::mangle).collect::<Vec<_>>().join("_"), r.mangle())
            }
            Ty::Unit => "Unit".into(),
        }
    }

    /// The `Reader` and `Writer` method of a number, `Bool`, `Char`,
    /// `String` or `Bytes`.
    fn method(&self) -> Option<&'static str> {
        Some(match self {
            Ty::Prim("Int") => "Int",
            Ty::Prim("c.Int") => "I32",
            Ty::Prim(p) => match *p {
                "i64" => "I64",
                "u64" => "U64",
                "i32" => "I32",
                "u32" => "U32",
                "i16" => "I16",
                "u16" => "U16",
                "i8" => "I8",
                "u8" => "U8",
                "f64" => "F64",
                "f32" => "F32",
                "Bool" => "Bool",
                _ => "Char",
            },
            Ty::Str => "String",
            Ty::Bytes => "Bytes",
            _ => return None,
        })
    }

    /// The Kotlin type, with its nullability.
    fn kotlin(&self) -> String {
        match self {
            Ty::Prim(_) => match self.java(true).as_str() {
                "Integer" => "Int".into(),
                other => other.into(),
            },
            Ty::Str => "String".into(),
            Ty::Bytes => "ByteArray".into(),
            Ty::Buffer => "java.nio.ByteBuffer".into(),
            Ty::Nullable(t) => format!("{}?", t.kotlin()),
            Ty::List(t) => format!("List<{}>", t.kotlin()),
            Ty::Map(k, v) => format!("Map<{}, {}>", k.kotlin(), v.kotlin()),
            Ty::Value(n) | Ty::Enum(n) | Ty::Class(n) => n.clone(),
            Ty::Array(p) => match Ty::Prim(p).java(false).as_str() {
                "long" => "LongArray".into(),
                "int" => "IntArray".into(),
                "short" => "ShortArray".into(),
                "double" => "DoubleArray".into(),
                _ => "FloatArray".into(),
            },
            Ty::Fn(a, r, _) => {
                format!("({}) -> {}", a.iter().map(Ty::kotlin).collect::<Vec<_>>().join(", "), r.kotlin())
            }
            Ty::Unit => "Unit".into(),
        }
    }

    /// The Java type; `boxed` where a reference is needed.
    fn java(&self, boxed: bool) -> String {
        let (prim, boxed_name) = match self {
            Ty::Prim(p) => match *p {
                "Int" | "i64" | "u64" | "u32" => ("long", "Long"),
                "i32" | "u16" | "Char" | "c.Int" => ("int", "Integer"),
                "i16" | "u8" => ("short", "Short"),
                "i8" => ("byte", "Byte"),
                "f64" => ("double", "Double"),
                "f32" => ("float", "Float"),
                _ => ("boolean", "Boolean"),
            },
            Ty::Str => return "String".into(),
            Ty::Bytes => return "byte[]".into(),
            Ty::Buffer => return "java.nio.ByteBuffer".into(),
            Ty::Nullable(t) => return t.java(true),
            Ty::List(t) => return format!("java.util.List<{}>", t.java(true)),
            Ty::Map(k, v) => return format!("java.util.Map<{}, {}>", k.java(true), v.java(true)),
            Ty::Value(n) | Ty::Enum(n) | Ty::Class(n) | Ty::Fn(_, _, n) => return n.clone(),
            Ty::Array(p) => return format!("{}[]", Ty::Prim(p).java(false)),
            Ty::Unit => return "void".into(),
        };
        if boxed { boxed_name.into() } else { prim.into() }
    }
}

/// A type written in a signature: `List<Int>`, `Span?`.
fn ty_of(node: &dovy_syntax::SyntaxNode, names: &Names) -> Result<Ty, String> {
    let (values, enums) = (&names.values, &names.enums);
    use dovy_syntax::SyntaxKind::*;
    match node.kind() {
        NULLABLE_TYPE => {
            let inner = node.children().next().ok_or("a nullable type without its type")?;
            let t = ty_of(&inner, names)?;
            if matches!(t, Ty::Nullable(_)) {
                return Err(format!("`{}` is nullable twice", node.text()));
            }
            Ok(Ty::Nullable(Box::new(t)))
        }
        PATH_TYPE => {
            let name: String = node
                .children()
                .find(|n| n.kind() == PATH)
                .map(|p| p.text().to_string())
                .unwrap_or_default()
                .split_whitespace()
                .collect();
            let args: Vec<dovy_syntax::SyntaxNode> = node
                .children()
                .find(|n| n.kind() == TYPE_ARGS)
                .map(|a| a.children().filter(|n| n.kind() != ANNOTATION).collect())
                .unwrap_or_default();
            match (name.as_str(), args.len()) {
                ("String", 0) => Ok(Ty::Str),
                ("Bytes", 0) => Ok(Ty::Bytes),
                ("Unit", 0) => Ok(Ty::Unit),
                ("List", 1) => Ok(Ty::List(Box::new(ty_of(&args[0], names)?))),
                ("Map", 2) => Ok(Ty::Map(Box::new(ty_of(&args[0], names)?), Box::new(ty_of(&args[1], names)?))),
                (n, 0) if PRIMS.contains(&n) => Ok(Ty::Prim(PRIMS.iter().find(|p| **p == n).unwrap())),
                (n, 0) if values.iter().any(|v| v == n) => Ok(Ty::Value(n.to_string())),
                (n, 0) if enums.iter().any(|v| v == n) => Ok(Ty::Enum(n.to_string())),
                (n, 0) if names.classes.iter().any(|v| v == n) => Ok(Ty::Class(n.to_string())),
                _ => Err(format!(
                    "`{}` does not cross to Java yet: exported signatures take numbers, `Bool`, `Char`, `String`, `Bytes`, `List`, `Map`, nullable types, exported values, exported enums and exported shared classes",
                    node.text()
                )),
            }
        }
        _ => Err(format!("`{}` does not cross to Java yet", node.text())),
    }
}

/// The type of a parameter: what [`ty_of`] reads, or a function type,
/// which Java passes as a callback through the interface `iface`.
fn param_ty_of(node: &dovy_syntax::SyntaxNode, names: &Names, iface: &str) -> Result<Ty, String> {
    if node.kind() != dovy_syntax::SyntaxKind::FUN_TYPE {
        return ty_of(node, names);
    }
    let mut types = Vec::new();
    for c in node.children() {
        if c.kind() == dovy_syntax::SyntaxKind::FUN_TYPE {
            return Err(format!("`{}`: a callback does not take or give functions", node.text()));
        }
        types.push(ty_of(&c, names)?);
    }
    let ret = types.pop().ok_or_else(|| format!("`{}` has no result type", node.text()))?;
    if types.contains(&Ty::Unit) {
        return Err(format!("`{}`: a callback's parameter cannot be `Unit`", node.text()));
    }
    Ok(Ty::Fn(types, Box::new(ret), iface.to_string()))
}

/// `name` with its first letter in capitals, for the name of a callback's
/// interface.
fn capitalized(name: &str) -> String {
    let mut c = name.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The exported types signatures may name.
struct Names {
    values: Vec<String>,
    enums: Vec<String>,
    classes: Vec<String>,
}

/// What a wire function is to Java.
#[derive(Debug, Clone, PartialEq)]
enum Kind {
    /// A function of the library's class.
    Static,
    /// The constructor of an exported class.
    Constructor(String),
    /// A method of an exported class; its first parameter is the object.
    Method(String),
    /// A static function of an exported class.
    StaticOf(String),
    /// Forgets the handle of an exported class's object, which Java closed
    /// or no longer reaches.
    Drop(String),
}

/// An exported function: its Dovy name, its Java name, its parameters and
/// its result, with whether it is a `Result` (whose `Err` Java throws).
#[derive(Debug, Clone)]
struct Fun {
    name: String,
    java: String,
    params: Vec<(String, Ty)>,
    ret: Ty,
    result: bool,
    kind: Kind,
}

/// An exported value: its name and its fields.
#[derive(Debug, Clone)]
struct Value {
    name: String,
    fields: Vec<(String, Ty)>,
}

/// An exported enum without payloads: its name and its variants.
#[derive(Debug, Clone)]
struct Enum {
    name: String,
    variants: Vec<String>,
}

/// The words Java reserves, which a name gets `_` after.
const KEYWORDS: [&str; 53] = [
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "void",
    "volatile",
    "while",
    "true",
    "false",
    "null",
];

fn java_name(n: &str) -> String {
    if KEYWORDS.contains(&n) { format!("{n}_") } else { n.to_string() }
}

/// The `@Export` functions and values of the library's own files.
fn exported(files: &[&crate::project::File]) -> Result<(Vec<Fun>, Vec<Value>, Vec<Enum>, Vec<String>), String> {
    use dovy_syntax::SyntaxKind::*;
    let parses: Vec<_> = files.iter().map(|f| (f, dovy_syntax::parse(&f.text))).collect();
    let export_of = |decl: &dovy_syntax::SyntaxNode| {
        decl.children()
            .filter(|n| n.kind() == ANNOTATION)
            .find(|a| a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "Export"))
    };
    let name_of =
        |decl: &dovy_syntax::SyntaxNode| decl.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string());
    // The values and enums first: signatures name them.
    let mut names = Vec::new();
    let mut enum_names = Vec::new();
    let mut class_names = Vec::new();
    for (_, parse) in &parses {
        for decl in parse.syntax().children() {
            if decl.kind() == VALUE_DECL && export_of(&decl).is_some() {
                names.push(name_of(&decl).unwrap_or_default());
            }
            if decl.kind() == ENUM_DECL && export_of(&decl).is_some() {
                enum_names.push(name_of(&decl).unwrap_or_default());
            }
            if decl.kind() == CLASS_DECL && export_of(&decl).is_some() {
                class_names.push(name_of(&decl).unwrap_or_default());
            }
        }
    }
    let names = Names { values: names, enums: enum_names, classes: class_names };
    let typed = |n: &dovy_syntax::SyntaxNode| -> Option<(String, dovy_syntax::SyntaxNode)> {
        let pname = n.children().find(|c| c.kind() == NAME)?.text().to_string();
        let ty = n.children().find(|c| c.kind() != NAME && c.kind() != ANNOTATION && c.kind() != LITERAL)?;
        Some((pname, ty))
    };
    // The parameters and result of a function declaration.
    // A callback parameter's interface is named `<prefix><Param>`.
    let signature = |decl: &dovy_syntax::SyntaxNode,
                     wrap: &dyn Fn(String) -> String,
                     prefix: &str|
     -> Result<(Vec<(String, Ty)>, Ty, bool), String> {
        let mut params = Vec::new();
        if let Some(list) = decl.children().find(|n| n.kind() == PARAM_LIST) {
            for p in list.children().filter(|n| n.kind() == PARAM) {
                let (pname, ty) = typed(&p)
                    .ok_or_else(|| wrap("an exported function needs a written type for each parameter".into()))?;
                let iface = format!("{prefix}{}", capitalized(&java_name(&pname)));
                params.push((pname, param_ty_of(&ty, &names, &iface).map_err(wrap)?));
            }
        }
        let ret = decl.children().find(|n| n.kind() == RET_TYPE).and_then(|r| r.children().next());
        let (ret, result) = match ret {
            None => (Ty::Unit, false),
            Some(r) => {
                let is_result = r.kind() == PATH_TYPE
                    && r.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "Result");
                if is_result {
                    let ok = r
                        .children()
                        .find(|n| n.kind() == TYPE_ARGS)
                        .and_then(|a| a.children().next())
                        .ok_or_else(|| wrap("a `Result` without its type".into()))?;
                    (ty_of(&ok, &names).map_err(wrap)?, true)
                } else {
                    (ty_of(&r, &names).map_err(wrap)?, false)
                }
            }
        };
        Ok((params, ret, result))
    };
    let mut funs = Vec::new();
    let mut values = Vec::new();
    let mut enums = Vec::new();
    let mut drops = Vec::new();
    for (f, parse) in &parses {
        for decl in parse.syntax().children() {
            let Some(export) = export_of(&decl) else { continue };
            let name = name_of(&decl).unwrap_or_default();
            let wrap = |e: String| format!("{}: `{name}`: {e}", f.display);
            match decl.kind() {
                FUN_DECL => {
                    let java = export
                        .descendants_with_tokens()
                        .find(|t| t.kind() == STR_TEXT)
                        .map(|t| t.to_string())
                        .unwrap_or_else(|| name.clone());
                    let (params, ret, result) = signature(&decl, &wrap, &capitalized(&java_name(&java)))?;
                    funs.push(Fun { name, java: java_name(&java), params, ret, result, kind: Kind::Static });
                }
                CLASS_DECL => {
                    let shared = decl
                        .children()
                        .filter(|n| n.kind() == MODIFIERS)
                        .any(|m| m.children_with_tokens().any(|t| t.kind() == SHARED_KW));
                    if !shared {
                        return Err(wrap(
                            "an exported class is a `shared class`: Java calls it from any thread".into(),
                        ));
                    }
                    let me = Ty::Class(name.clone());
                    if let Some(header) = decl.children().find(|n| n.kind() == HEADER) {
                        let mut params = Vec::new();
                        for p in header.children().filter(|n| n.kind() == FIELD) {
                            let (fname, ty) = typed(&p)
                                .ok_or_else(|| wrap("an exported class needs a written type for each field".into()))?;
                            params.push((fname, ty_of(&ty, &names).map_err(wrap)?));
                        }
                        funs.push(Fun {
                            name: name.clone(),
                            java: name.clone(),
                            params,
                            ret: me.clone(),
                            result: false,
                            kind: Kind::Constructor(name.clone()),
                        });
                    }
                    let members = decl.children().find(|n| n.kind() == BODY).into_iter().flat_map(|b| b.children());
                    for m in members.filter(|m| m.kind() == FUN_DECL) {
                        let public = m
                            .children()
                            .find(|n| n.kind() == VISIBILITY)
                            .is_some_and(|v| v.text().to_string().trim() == "pub");
                        if !public {
                            continue;
                        }
                        let mname = name_of(&m).unwrap_or_default();
                        let wrap_m = |e: String| format!("{}: `{name}.{mname}`: {e}", f.display);
                        let is_static = m.children_with_tokens().any(|t| {
                            t.kind() == STATIC_KW
                                || t.as_node().is_some_and(|n| {
                                    n.kind() == MODIFIERS && n.children_with_tokens().any(|t| t.kind() == STATIC_KW)
                                })
                        });
                        let java = java_name(&mname);
                        if !is_static && ["close", "handle", "read", "write"].contains(&java.as_str()) {
                            return Err(wrap_m(format!(
                                "the Java class of an exported class has its own `{java}`; name the method otherwise"
                            )));
                        }
                        let (mut params, ret, result) =
                            signature(&m, &wrap_m, &format!("{name}{}", capitalized(&java)))?;
                        let kind = if is_static {
                            Kind::StaticOf(name.clone())
                        } else {
                            params.insert(0, ("__self".to_string(), me.clone()));
                            Kind::Method(name.clone())
                        };
                        funs.push(Fun { name: mname, java, params, ret, result, kind });
                    }
                    drops.push(Fun {
                        name: name.clone(),
                        java: "drop".into(),
                        params: vec![("__id".to_string(), Ty::Prim("Int"))],
                        ret: Ty::Unit,
                        result: false,
                        kind: Kind::Drop(name.clone()),
                    });
                }
                VALUE_DECL => {
                    let mut fields = Vec::new();
                    if let Some(header) = decl.children().find(|n| n.kind() == HEADER) {
                        for p in header.children().filter(|n| n.kind() == FIELD) {
                            let (fname, ty) = typed(&p)
                                .ok_or_else(|| wrap("an exported value needs a written type for each field".into()))?;
                            fields.push((fname, ty_of(&ty, &names).map_err(wrap)?));
                        }
                    }
                    values.push(Value { name, fields });
                }
                ENUM_DECL => {
                    let mut variants = Vec::new();
                    if let Some(list) = decl
                        .children()
                        .find(|n| n.kind() == BODY)
                        .and_then(|b| b.children().find(|n| n.kind() == VARIANT_LIST))
                    {
                        for v in list.children().filter(|n| n.kind() == VARIANT) {
                            if v.children().any(|c| c.kind() == VARIANT_FIELD) {
                                return Err(wrap(
                                    "an exported enum crosses to Java as a Java enum, so its variants carry no fields"
                                        .into(),
                                ));
                            }
                            variants.push(name_of(&v).unwrap_or_default());
                        }
                    }
                    enums.push(Enum { name, variants });
                }
                _ => {
                    return Err(format!(
                        "{}: `@Export` in a Java library goes on functions, values, enums and shared classes (chapter 15.5)",
                        f.display
                    ));
                }
            }
        }
    }
    funs.extend(drops);
    Ok((funs, values, enums, names.classes))
}

/// What a project of kind `java` builds besides its C library: the Java
/// sources, by their path under the source root, and its coordinates.
#[derive(Debug, Clone)]
pub struct JavaLib {
    pub group: String,
    pub artifact: String,
    pub version: String,
    pub release: u32,
    pub sources: Vec<(String, String)>,
    /// The JNI glue in C, for a release below 22 (and Android), built into
    /// `lib<name>_jni` beside the library.
    pub jni: Option<String>,
    /// The targets whose native libraries the jar carries besides this
    /// machine's.
    pub targets: Vec<String>,
    /// What `[package]` and `[lib.java]` say of the library, for its pom.
    pub about: crate::maven::About,
}

/// The first release whose classes call through the Foreign Function and
/// Memory API; below it they call through JNI glue.
pub const FFM_RELEASE: u32 = 22;

/// The glue of a Java library (a file of the root package) and its Java
/// sources.
pub fn add_glue(
    unit: &mut Unit,
    manifest: &dovy_pkg::manifest::Manifest,
    config: &dovy_pkg::manifest::JavaConfig,
    version: &str,
) -> Result<JavaLib, String> {
    let lib = unit.name.clone();
    let own: Vec<&crate::project::File> =
        unit.files.iter().zip(&unit.file_scope).filter(|(f, s)| **s == 0 && !f.generated).map(|(f, _)| f).collect();
    let package = own.iter().find(|f| f.path.ends_with("lib.dovy")).map(|f| f.package.clone()).unwrap_or_default();
    let (funs, values, enums, classes) = exported(&own)?;
    if funs.is_empty() {
        eprintln!("warning: the Java library `{lib}` exports nothing; mark the functions Java calls `@Export`");
    }
    let (group, artifact) = coordinates(&lib, config);
    let dovy = glue(&lib, &funs, &values, &enums, &classes);
    unit.files.push(crate::project::File {
        display: format!("<java>/{lib}.dovy"),
        path: PathBuf::from(format!("<java>/{lib}.dovy")),
        text: dovy,
        package,
        generated: true,
        script: false,
    });
    unit.file_scope.push(0);
    // Android's runtime has no Foreign Function and Memory API, and the
    // AAR of a library that lists an Android target shares the jar's
    // classes, so such a library calls through JNI everywhere.
    let jni = config.release < FFM_RELEASE
        || crate::targets::android(crate::targets::current())
        || config.targets.iter().any(|t| t.starts_with("android-"));
    let sources = java_sources(&lib, &group, &artifact, version, &funs, &values, &enums, &classes, jni);
    let glue_c = jni.then(|| jni_glue(&lib, &group, &artifact, funs.len()));
    Ok(JavaLib {
        group,
        artifact,
        version: version.to_string(),
        release: config.release,
        sources,
        jni: glue_c,
        targets: config.targets.clone(),
        about: crate::maven::about(manifest),
    })
}

/// The Maven group and artifact of the Java library `lib`: as `[lib.java]`
/// gives them, else the artifact is the name with `-` for `_` and the group
/// the artifact without `-`.
pub fn coordinates(lib: &str, config: &dovy_pkg::manifest::JavaConfig) -> (String, String) {
    let artifact = config.artifact.clone().unwrap_or_else(|| lib.replace('_', "-"));
    let group = config.group.clone().unwrap_or_else(|| artifact.replace('-', ""));
    (group, artifact)
}

/// A name as a C identifier.
fn c_ident(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

/// Every type that has helpers, inner ones first, each once.
fn collect(t: &Ty, out: &mut Vec<Ty>) {
    match t {
        Ty::Nullable(i) | Ty::List(i) => collect(i, out),
        Ty::Map(k, v) => {
            collect(k, out);
            collect(v, out);
        }
        Ty::Fn(a, r, _) => {
            for x in a {
                collect(x, out);
            }
            collect(r, out);
        }
        _ => {}
    }
    if matches!(t, Ty::Nullable(_) | Ty::List(_) | Ty::Map(..) | Ty::Fn(..)) && !out.contains(t) {
        out.push(t.clone());
    }
}

/// Dovy code that reads a `t` from the reader `r`.
fn dovy_read(t: &Ty) -> String {
    match t.method() {
        Some(m) => format!("__r.get{m}()"),
        None => format!("__javaRead{}(__r)", t.mangle()),
    }
}

/// A Dovy statement that writes `e`, a `t`, with the writer `w`.
fn dovy_write(t: &Ty, e: &str) -> String {
    match t.method() {
        Some(m) => format!("__w.put{m}({e})"),
        None => format!("__javaWrite{}(__w, {e})", t.mangle()),
    }
}

/// The Dovy glue: a reader and a writer for each value and composite
/// type, and for each function a body and its C wrapper.
fn glue(lib: &str, funs: &[Fun], values: &[Value], enums: &[Enum], classes: &[String]) -> String {
    let mut out = format!(
        "// Generated by `dovy`: the Java library `{lib}` (chapter 15.5). Do not edit.\n\nimport javalib\nimport javalib.{{Reader, Writer}}\n\n"
    );
    let mut composite = Vec::new();
    for v in values {
        for (_, t) in &v.fields {
            collect(t, &mut composite);
        }
    }
    for f in funs {
        for (_, t) in &f.params {
            collect(t, &mut composite);
        }
        collect(&f.ret, &mut composite);
    }
    for v in values {
        let n = &v.name;
        out.push_str(&format!("fun __javaReadV{n}(__r: Reader): {n} {{\n"));
        for (f, t) in &v.fields {
            out.push_str(&format!("    let {f} = {}\n", dovy_read(t)));
        }
        let fields: Vec<&str> = v.fields.iter().map(|(f, _)| f.as_str()).collect();
        out.push_str(&format!("    return {n}({})\n}}\n\n", fields.join(", ")));
        out.push_str(&format!("fun __javaWriteV{n}(__w: Writer, __v: {n}) {{\n"));
        for (f, t) in &v.fields {
            out.push_str(&format!("    {}\n", dovy_write(t, &format!("__v.{f}"))));
        }
        out.push_str("}\n\n");
    }
    for e in enums {
        let n = &e.name;
        out.push_str(&format!("fun __javaReadE{n}(__r: Reader): {n} {{\n    return match Int(__r.getI32()) {{\n"));
        for (k, v) in e.variants.iter().enumerate() {
            out.push_str(&format!("        {k} -> {n}.{v}\n"));
        }
        out.push_str(&format!("        else -> fail(\"Java passed no variant of `{n}`\")\n    }}\n}}\n\n"));
        out.push_str(&format!("fun __javaWriteE{n}(__w: Writer, __v: {n}) {{\n    let k = match __v {{\n"));
        for (k, v) in e.variants.iter().enumerate() {
            out.push_str(&format!("        {n}.{v} -> {k}\n"));
        }
        out.push_str("    }\n    __w.putI32(i32(k))\n}\n\n");
    }
    for n in classes {
        // The objects Java holds, by their handles.
        out.push_str(&format!(
            "shared class __JavaHandles{n} {{\n    var items: Map<Int, {n}> = [:]\n    var next = 1\n\n    pub fun put(v: {n}): Int {{\n        let id = next\n        next += 1\n        items[id] = v\n        return id\n    }}\n\n    pub fun get(id: Int): {n}? = items[id]\n\n    pub fun drop(id: Int) {{\n        items.remove(id)\n    }}\n}}\n\nlazy let __javaHandles{n} = __JavaHandles{n}()\n\n"
        ));
        out.push_str(&format!(
            "fun __javaReadC{n}(__r: Reader): {n} = __javaHandles{n}.get(__r.getInt()) ?? fail(\"Java used a closed `{n}`\")\n\nfun __javaWriteC{n}(__w: Writer, __v: {n}) {{\n    __w.putInt(__javaHandles{n}.put(__v))\n}}\n\n"
        ));
    }
    for t in &composite {
        let m = t.mangle();
        let d = t.dovy();
        match t {
            Ty::Nullable(i) => {
                out.push_str(&format!(
                    "fun __javaRead{m}(__r: Reader): {d} {{\n    if __r.has() {{\n        return {}\n    }}\n    return null\n}}\n\n",
                    dovy_read(i)
                ));
                out.push_str(&format!(
                    "fun __javaWrite{m}(__w: Writer, __v: {d}) {{\n    if __v != null {{\n        __w.has(true)\n        {}\n    }} else {{\n        __w.has(false)\n    }}\n}}\n\n",
                    dovy_write(i, "__v")
                ));
            }
            Ty::List(i) => {
                out.push_str(&format!(
                    "fun __javaRead{m}(__r: Reader): {d} {{\n    let n = __r.count()\n    var out: {d} = []\n    out.reserve(n)\n    for _ in 0..<n {{\n        out.add({})\n    }}\n    return out\n}}\n\n",
                    dovy_read(i)
                ));
                out.push_str(&format!(
                    "fun __javaWrite{m}(__w: Writer, __v: {d}) {{\n    __w.count(__v.count)\n    for x in __v {{\n        {}\n    }}\n}}\n\n",
                    dovy_write(i, "x")
                ));
            }
            Ty::Map(k, v) => {
                out.push_str(&format!(
                    "fun __javaRead{m}(__r: Reader): {d} {{\n    let n = __r.count()\n    var out: {d} = [:]\n    for _ in 0..<n {{\n        let k = {}\n        out[k] = {}\n    }}\n    return out\n}}\n\n",
                    dovy_read(k),
                    dovy_read(v)
                ));
                out.push_str(&format!(
                    "fun __javaWrite{m}(__w: Writer, __v: {d}) {{\n    __w.count(__v.count)\n    for (k, x) in __v {{\n        {}\n        {}\n    }}\n}}\n\n",
                    dovy_write(k, "k"),
                    dovy_write(v, "x")
                ));
            }
            Ty::Fn(a, r, _) => {
                // A callback: a Dovy function that calls Java's through its id.
                let ps: Vec<String> = (0..a.len()).map(|k| format!("a{k}")).collect();
                let head = if ps.is_empty() { "{ ->".to_string() } else { format!("{{ {} ->", ps.join(", ")) };
                let mut body = String::from("        let __w = Writer()\n");
                for (k, x) in a.iter().enumerate() {
                    body.push_str(&format!("        {}\n", dovy_write(x, &format!("a{k}"))));
                }
                out.push_str(&format!(
                    "fun __javaRead{m}(__r: Reader): {d} {{\n    let __id = __r.getInt()\n    return {head}\n{body}        __javaAnswer{m}(javalib.__callback(__id, __w))\n    }}\n}}\n\n"
                ));
                if **r == Ty::Unit {
                    out.push_str(&format!("fun __javaAnswer{m}(__r: Reader) {{\n    _ = __r\n}}\n\n"));
                } else {
                    out.push_str(&format!("fun __javaAnswer{m}(__r: Reader): {} = {}\n\n", r.dovy(), dovy_read(r)));
                }
            }
            _ => {}
        }
    }
    let c = c_ident(lib);
    for (i, f) in funs.iter().enumerate() {
        out.push_str(&format!("fun __javaBody{i}(__r: Reader, __w: Writer): String? {{\n"));
        for (p, t) in &f.params {
            out.push_str(&format!("    let {p} = {}\n", dovy_read(t)));
        }
        let args: Vec<&str> = f.params.iter().map(|(p, _)| p.as_str()).collect();
        let call = match &f.kind {
            Kind::Static | Kind::Constructor(_) => format!("{}({})", f.name, args.join(", ")),
            Kind::StaticOf(c) => format!("{c}.{}({})", f.name, args.join(", ")),
            Kind::Method(_) => format!("{}.{}({})", args[0], f.name, args[1..].join(", ")),
            Kind::Drop(c) => format!("__javaHandles{c}.drop(__id)"),
        };
        if f.result {
            out.push_str(&format!(
                "    let __v = match {call} {{\n        Ok(x) -> x\n        Err(e) -> return e.message\n    }}\n"
            ));
        } else if f.ret == Ty::Unit {
            out.push_str(&format!("    {call}\n"));
        } else {
            out.push_str(&format!("    let __v = {call}\n"));
        }
        if f.ret != Ty::Unit {
            out.push_str(&format!("    {}\n", dovy_write(&f.ret, "__v")));
        }
        out.push_str("    return null\n}\n\n");
        out.push_str(&format!(
            "@Export(\"dovy_java_{c}_{i}\")\nfun __java{i}(input: Ptr<u8>?, length: Int): Ptr<u8>? =\n    javalib.__call(input, length, {{ r, w -> __javaBody{i}(r, w) }})\n\n"
        ));
    }
    out.push_str(&format!(
        "@Export(\"dovy_java_{c}_free\")\nfun __javaFree(p: Ptr<u8>?) {{\n    javalib.__free(p)\n}}\n\n@Export(\"dovy_java_{c}_dispatch\")\nfun __javaDispatch(f: @Convention(C) (Int, Ptr<u8>?, Int) -> Ptr<u8>?) {{\n    javalib.__setDispatch(f)\n}}\n"
    ));
    out
}

/// The Java class name of an artifact: `text-kit` is `TextKit`.
fn class_name(artifact: &str) -> String {
    let mut out = String::new();
    for word in artifact.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()) {
        let mut cs = word.chars();
        if let Some(first) = cs.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(cs);
        }
    }
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert_str(0, "Lib");
    }
    out
}

/// The Java package of the classes: the group, then the artifact.
fn java_package(group: &str, artifact: &str) -> String {
    let part = |s: &str| {
        let p: String = s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect::<String>().to_lowercase();
        if p.is_empty() || p.starts_with(|c: char| c.is_ascii_digit()) || KEYWORDS.contains(&p.as_str()) {
            format!("_{p}")
        } else {
            p
        }
    };
    let mut parts: Vec<String> = group.split('.').filter(|s| !s.is_empty()).map(part).collect();
    parts.push(part(artifact));
    parts.join(".")
}

/// Java code that reads a `t` from the reader `r`; the helpers are
/// methods of the class `native`.
fn java_read(t: &Ty, native: &str) -> String {
    match t {
        Ty::Array(p) => format!("__r.get{}s()", array_word(p)),
        Ty::Value(n) | Ty::Enum(n) | Ty::Class(n) => format!("{n}.read(__r)"),
        _ => match t.method() {
            Some(m) => format!("__r.get{m}()"),
            None => format!("{native}.read{}(__r)", t.mangle()),
        },
    }
}

/// A Java statement that writes `e`, a `t`, with the writer `w`.
fn java_write(t: &Ty, e: &str, native: &str) -> String {
    match t {
        Ty::Buffer => format!("__w.putBuffer({e});"),
        Ty::Array(p) => format!("__w.put{}s({e});", array_word(p)),
        Ty::Value(_) | Ty::Enum(_) | Ty::Class(_) => format!("{e}.write(__w);"),
        Ty::Fn(_, _, n) => {
            let class = native.strip_suffix("Native").unwrap_or(native);
            format!("__w.putInt(__callbacks.add(java.util.Objects.requireNonNull({e}, \"{e}\"), {class}::__run{n}));")
        }
        _ => match t.method() {
            Some(m) => format!("__w.put{m}({e});"),
            None => format!("{native}.write{}(__w, {e});", t.mangle()),
        },
    }
}

/// The Java sources: the class of the library's functions, a record for
/// each value, its two exceptions, and the native glue.
fn java_sources(
    lib: &str,
    group: &str,
    artifact: &str,
    version: &str,
    funs: &[Fun],
    values: &[Value],
    enums: &[Enum],
    classes: &[String],
    jni: bool,
) -> Vec<(String, String)> {
    let class = class_name(artifact);
    let pkg = java_package(group, artifact);
    let dir = pkg.replace('.', "/");
    let head = format!(
        "// Generated by `dovy` from the Dovy library `{lib}` (chapter 15.5). Do not edit.\npackage {pkg};\n\n"
    );
    let native = format!("{class}Native");
    let mut out = Vec::new();
    // The functions.
    let mut s = format!(
        "{head}/** The functions of the Dovy library `{lib}`. */\npublic final class {class} {{\n    private {class}() {{}}\n"
    );
    for (i, f) in funs.iter().enumerate().filter(|(_, f)| f.kind == Kind::Static) {
        s.push_str(&java_methods(f, i, &class, &native, "public static"));
    }
    // The callbacks: an interface each, and here what runs one on the
    // arguments Dovy passed.
    let mut seen = Vec::new();
    for f in funs {
        for (p, t) in &f.params {
            let Ty::Fn(args, ret, n) = t else { continue };
            if seen.contains(n) {
                continue;
            }
            seen.push(n.clone());
            let names: Vec<String> = (0..args.len()).map(|k| format!("a{k}")).collect();
            let decl: Vec<String> = args.iter().zip(&names).map(|(t, a)| format!("{} {a}", t.java(false))).collect();
            let owner = match &f.kind {
                Kind::Static => format!("`{}`", f.name),
                Kind::Method(c) | Kind::StaticOf(c) | Kind::Constructor(c) | Kind::Drop(c) => {
                    format!("`{c}.{}`", f.name)
                }
            };
            out.push((
                format!("{dir}/{n}.java"),
                format!(
                    "{head}/** The callback `{p}` of {owner}: Dovy calls it, on a thread of its own, while that call runs. */\n@FunctionalInterface\npublic interface {n} {{\n    {} call({});\n}}\n",
                    ret.java(false),
                    decl.join(", ")
                ),
            ));
            s.push_str(&format!("\n    static void __run{n}({n} __f, {native}.In __r, {native}.Out __w) {{\n"));
            for (t, a) in args.iter().zip(&names) {
                s.push_str(&format!("        {} {a} = {};\n", t.java(false), java_read(t, &native)));
            }
            if **ret == Ty::Unit {
                s.push_str(&format!("        __f.call({});\n", names.join(", ")));
            } else {
                s.push_str(&format!("        {} __v = __f.call({});\n", ret.java(false), names.join(", ")));
                s.push_str(&format!("        {}\n", java_write(ret, "__v", &native)));
            }
            s.push_str("    }\n");
        }
    }
    s.push_str("}\n");
    out.push((format!("{dir}/{class}.java"), s));
    out.push((format!("kotlin/{dir}/{class}.kt"), kotlin_interface(lib, &pkg, &class, funs)));
    // The exported classes.
    for n in classes {
        let drop = funs.iter().position(|f| f.kind == Kind::Drop(n.clone())).unwrap_or(0);
        let mut s = format!(
            "{head}/**\n * The Dovy object `{n}`: a handle to it, which {lib} forgets when the object is closed or no longer\n * reachable.\n */\npublic final class {n} implements AutoCloseable {{\n    private final long handle;\n    private final Release release;\n    private final java.lang.ref.Cleaner.Cleanable cleanable;\n\n    private {n}(long handle, Void owned) {{\n        this.handle = handle;\n        this.release = new Release(handle);\n        this.cleanable = {native}.Cleaning.CLEANER.register(this, release);\n    }}\n"
        );
        for (i, f) in funs.iter().enumerate() {
            match &f.kind {
                Kind::Constructor(c) if c == n => {
                    let params: Vec<String> =
                        f.params.iter().map(|(p, t)| format!("{} {}", t.java(false), java_name(p))).collect();
                    let args: Vec<String> = f.params.iter().map(|(p, _)| java_name(p)).collect();
                    s.push_str(&format!(
                        "\n    public {n}({}) {{\n        this(make({}), (Void) null);\n    }}\n",
                        params.join(", "),
                        args.join(", ")
                    ));
                    let mut make = f.clone();
                    make.java = "make".into();
                    make.ret = Ty::Prim("Int");
                    s.push_str(&java_method(&make, i, &class, &native, "private static"));
                }
                Kind::Method(c) if c == n => s.push_str(&java_methods(f, i, &class, &native, "public")),
                Kind::StaticOf(c) if c == n => s.push_str(&java_methods(f, i, &class, &native, "public static")),
                _ => {}
            }
        }
        s.push_str(&format!(
            "\n    static {n} read({native}.In __r) {{\n        return new {n}(__r.getInt(), (Void) null);\n    }}\n\n    void write({native}.Out __w) {{\n        if (release.closed) {{\n            throw new IllegalStateException(\"this {n} is closed\");\n        }}\n        __w.putInt(handle);\n    }}\n\n    /** Forgets the Dovy object; this object can no longer be used. */\n    @Override\n    public void close() {{\n        cleanable.clean();\n    }}\n\n    private static final class Release implements Runnable {{\n        private final long handle;\n        volatile boolean closed;\n\n        Release(long handle) {{\n            this.handle = handle;\n        }}\n\n        @Override\n        public void run() {{\n            closed = true;\n            {native}.Out __w = new {native}.Out();\n            __w.putInt(handle);\n            {native}.call({drop}, __w);\n        }}\n    }}\n}}\n"
        ));
        out.push((format!("{dir}/{n}.java"), s));
    }
    // The values.
    for v in values {
        let fields: Vec<String> = v.fields.iter().map(|(f, t)| format!("{} {}", t.java(false), java_name(f))).collect();
        let mut s =
            format!("{head}/** The Dovy value `{}`. */\npublic record {}({}) {{\n", v.name, v.name, fields.join(", "));
        s.push_str(&format!("    static {} read({native}.In __r) {{\n", v.name));
        let mut names = Vec::new();
        for (f, t) in &v.fields {
            let n = format!("{}_", java_name(f));
            s.push_str(&format!("        {} {n} = {};\n", t.java(false), java_read(t, &native)));
            names.push(n);
        }
        s.push_str(&format!("        return new {}({});\n    }}\n\n", v.name, names.join(", ")));
        s.push_str(&format!("    void write({native}.Out __w) {{\n"));
        for (f, t) in &v.fields {
            s.push_str(&format!("        {}\n", java_write(t, &java_name(f), &native)));
        }
        s.push_str("    }\n}\n");
        out.push((format!("{dir}/{}.java", v.name), s));
    }
    // The enums.
    for e in enums {
        let n = &e.name;
        let variants: Vec<String> = e.variants.iter().map(|v| java_name(v)).collect();
        out.push((
            format!("{dir}/{n}.java"),
            format!(
                "{head}/** The Dovy enum `{n}`. */\npublic enum {n} {{\n    {};\n\n    private static final {n}[] ALL = values();\n\n    static {n} read({native}.In __r) {{\n        return ALL[__r.getI32()];\n    }}\n\n    void write({native}.Out __w) {{\n        __w.putI32(ordinal());\n    }}\n}}\n",
                variants.join(", ")
            ),
        ));
    }
    // The exceptions.
    out.push((
        format!("{dir}/{class}Exception.java"),
        format!(
            "{head}/** The `Err` of a function of `{lib}` that gives a `Result`: the text of its error. */\npublic class {class}Exception extends Exception {{\n    public {class}Exception(String message) {{\n        super(message);\n    }}\n}}\n"
        ),
    ));
    out.push((
        format!("{dir}/{class}Failure.java"),
        format!(
            "{head}/** A failure of a function of `{lib}`: its message, then Dovy's stack. */\npublic class {class}Failure extends RuntimeException {{\n    public {class}Failure(String message) {{\n        super(message);\n    }}\n\n    public {class}Failure(String message, Throwable cause) {{\n        super(message, cause);\n    }}\n}}\n"
        ),
    ));
    // The native glue and the helpers of the composite types.
    let mut composite = Vec::new();
    for v in values {
        for (_, t) in &v.fields {
            collect(t, &mut composite);
        }
    }
    for f in funs {
        for (_, t) in &f.params {
            collect(t, &mut composite);
        }
        collect(&f.ret, &mut composite);
    }
    let mut helpers = String::new();
    for t in &composite {
        let m = t.mangle();
        let j = t.java(true);
        match t {
            Ty::Nullable(i) => {
                helpers.push_str(&format!(
                    "    static {j} read{m}(In __r) {{\n        return __r.has() ? {} : null;\n    }}\n\n    static void write{m}(Out __w, {j} __v) {{\n        if (__v == null) {{\n            __w.has(false);\n        }} else {{\n            __w.has(true);\n            {}\n        }}\n    }}\n\n",
                    boxed_read(i, &native),
                    java_write(i, "__v", &native)
                ));
            }
            Ty::List(i) => {
                helpers.push_str(&format!(
                    "    static {j} read{m}(In __r) {{\n        int n = __r.count();\n        java.util.ArrayList<{}> out = new java.util.ArrayList<>(n);\n        for (int k = 0; k < n; k++) {{\n            out.add({});\n        }}\n        return out;\n    }}\n\n    static void write{m}(Out __w, {j} __v) {{\n        __w.count(__v.size());\n        for ({} x : __v) {{\n            {}\n        }}\n    }}\n\n",
                    i.java(true),
                    java_read(i, &native),
                    i.java(true),
                    java_write(i, "x", &native)
                ));
            }
            Ty::Map(k, v) => {
                helpers.push_str(&format!(
                    "    static {j} read{m}(In __r) {{\n        int n = __r.count();\n        java.util.LinkedHashMap<{}, {}> out = new java.util.LinkedHashMap<>();\n        for (int i = 0; i < n; i++) {{\n            {} k = {};\n            out.put(k, {});\n        }}\n        return out;\n    }}\n\n    static void write{m}(Out __w, {j} __v) {{\n        __w.count(__v.size());\n        for (java.util.Map.Entry<{}, {}> e : __v.entrySet()) {{\n            {}\n            {}\n        }}\n    }}\n\n",
                    k.java(true),
                    v.java(true),
                    k.java(true),
                    java_read(k, &native),
                    java_read(v, &native),
                    k.java(true),
                    v.java(true),
                    java_write(k, "e.getKey()", &native),
                    java_write(v, "e.getValue()", &native)
                ));
            }
            _ => {}
        }
    }
    let lib_c = c_ident(lib);
    let symbols: Vec<String> = (0..funs.len()).map(|i| format!("\"dovy_java_{lib_c}_{i}\"")).collect();
    // Through JNI, the loading and the call differ; the wire is the same.
    let template = if jni {
        let tail = NATIVE.find(WIRE_START).expect("the wire classes are in the template");
        format!("{NATIVE_JNI}{}", &NATIVE[tail..])
    } else {
        NATIVE.to_string()
    };
    out.push((
        format!("{dir}/{native}.java"),
        format!(
            "{head}{}",
            template
                .replace("%COUNT%", &funs.len().to_string())
                .replace("%NATIVE%", &native)
                .replace("%CLASS%", &class)
                .replace("%LIBC%", &lib_c)
                .replace("%LIB%", lib)
                .replace("%ARTIFACT%", artifact)
                .replace("%VERSION%", version)
                .replace("%SYMBOLS%", &symbols.join(", "))
                .replace("%HELPERS%", &helpers)
        ),
    ));
    out
}

/// The numbers a list of which Java also passes and takes as a primitive
/// array, with the word of the `In`/`Out` methods that copy it in one block.
const ARRAY_PRIMS: [(&str, &str); 6] =
    [("Int", "Long"), ("i64", "Long"), ("i32", "Int"), ("i16", "Short"), ("f64", "Double"), ("f32", "Float")];

fn array_word(p: &str) -> &'static str {
    ARRAY_PRIMS.iter().find(|(q, _)| *q == p).map(|(_, w)| *w).unwrap_or("Long")
}

/// A list of numbers that crosses as an array too.
fn as_array(t: &Ty) -> Option<Ty> {
    match t {
        Ty::List(i) => match **i {
            Ty::Prim(p) => ARRAY_PRIMS.iter().find(|(q, _)| *q == p).map(|(q, _)| Ty::Array(q)),
            _ => None,
        },
        _ => None,
    }
}

/// The method `java_method` writes, and its array form when a parameter
/// or the result is a list of numbers: the lists as primitive arrays, under
/// the same name, or `<name>Array` when the result is one.
fn java_methods(f: &Fun, i: usize, class: &str, native: &str, modifiers: &str) -> String {
    let mut s = java_method(f, i, class, native, modifiers);
    let mut a = f.clone();
    let mut changed = false;
    for (_, t) in a.params.iter_mut() {
        if let Some(arr) = as_array(t) {
            *t = arr;
            changed = true;
        }
    }
    if let Some(arr) = as_array(&a.ret) {
        a.ret = arr;
        a.java = format!("{}Array", a.java);
        changed = true;
    }
    if changed {
        s.push_str(&java_method(&a, i, class, native, modifiers));
    }
    if let Some(b) = buffer_form(f) {
        s.push_str(&java_method(&b, i, class, native, modifiers));
    }
    s
}

/// The buffer form of a function that takes `Bytes`: the same function
/// with `ByteBuffer` for each, read in place when the buffer is direct.
fn buffer_form(f: &Fun) -> Option<Fun> {
    if !f.params.iter().any(|(_, t)| *t == Ty::Bytes) {
        return None;
    }
    let mut b = f.clone();
    for (_, t) in b.params.iter_mut() {
        if *t == Ty::Bytes {
            *t = Ty::Buffer;
        }
    }
    Some(b)
}

/// A Java method calling wire function `i`; for a method of an exported
/// class, the object is `this`.
fn java_method(f: &Fun, i: usize, class: &str, native: &str, modifiers: &str) -> String {
    let receiver = matches!(f.kind, Kind::Method(_));
    let own = if receiver { &f.params[1..] } else { &f.params[..] };
    let params: Vec<String> = own.iter().map(|(p, t)| format!("{} {}", t.java(false), java_name(p))).collect();
    let throws = if f.result { format!(" throws {class}Exception") } else { String::new() };
    let mut s = format!("\n    {modifiers} {} {}({}){throws} {{\n", f.ret.java(false), f.java, params.join(", "));
    // A call that passes callbacks keeps them while it runs, and throws
    // again what one of them threw.
    let callbacks = own.iter().any(|(_, t)| matches!(t, Ty::Fn(..)));
    let mut lines = vec![format!("{native}.Out __w = new {native}.Out();")];
    if receiver {
        lines.push("write(__w);".into());
    }
    for (p, t) in own {
        lines.push(java_write(t, &java_name(p), native));
    }
    if callbacks {
        lines.push(format!("{native}.In __r;"));
        lines.push(format!(
            "try {{\n    __r = {native}.call({i}, __w);\n}} catch ({class}Failure __e) {{\n    throw __callbacks.rethrow(__e);\n}}"
        ));
    } else {
        lines.push(format!("{native}.In __r = {native}.call({i}, __w);"));
    }
    // A direct buffer is read in place: it stays reachable until then.
    for (p, t) in own {
        if *t == Ty::Buffer {
            lines.push(format!("java.lang.ref.Reference.reachabilityFence({});", java_name(p)));
        }
    }
    if f.result {
        lines.push(format!("if (__r.status == 1) {{\n    throw new {class}Exception(__r.getString());\n}}"));
    }
    if f.ret != Ty::Unit {
        lines.push(format!("return {};", java_read(&f.ret, native)));
    }
    let indent = if callbacks { "            " } else { "        " };
    if callbacks {
        s.push_str(&format!("        try ({native}.Callbacks __callbacks = new {native}.Callbacks()) {{\n"));
    }
    for l in lines {
        for part in l.lines() {
            s.push_str(&format!("{indent}{part}\n"));
        }
    }
    if callbacks {
        s.push_str("        }\n");
    }
    s.push_str("    }\n");
    s
}

/// Kotlin's hard keywords, which a name must quote.
const KOTLIN_KEYWORDS: [&str; 28] = [
    "as",
    "break",
    "class",
    "continue",
    "do",
    "else",
    "false",
    "for",
    "fun",
    "if",
    "in",
    "interface",
    "is",
    "null",
    "object",
    "package",
    "return",
    "super",
    "this",
    "throw",
    "true",
    "try",
    "typealias",
    "typeof",
    "val",
    "var",
    "when",
    "while",
];

fn kotlin_name(n: &str) -> String {
    let j = java_name(n);
    let j = j.strip_suffix('_').filter(|b| KOTLIN_KEYWORDS.contains(b) || java_name(b) != *b).unwrap_or(&j).to_string();
    if KOTLIN_KEYWORDS.contains(&j.as_str()) { format!("`{j}`") } else { j }
}

/// The Kotlin interface of a Java library: the library's functions as
/// Kotlin functions, with Kotlin's types (nullability where Java has only
/// references, `LongArray` and the other primitive arrays), and a
/// function that may fail answering `kotlin.Result` with the library's
/// exception in it. They call the Java class, so the Kotlin file is
/// compiled with the jar (or the AAR) on the class path.
fn kotlin_interface(lib: &str, pkg: &str, class: &str, funs: &[Fun]) -> String {
    let mut s = format!(
        "// Generated by `dovy` from the Dovy library `{lib}` (chapter 15.5). Do not edit.\n@file:JvmName(\"{class}Kotlin\")\n\npackage {pkg}\n"
    );
    let mut seen = std::collections::HashSet::new();
    for f in funs.iter().filter(|f| f.kind == Kind::Static) {
        let mut forms = vec![(f.params.clone(), f.ret.clone(), f.java.clone())];
        if let Some(arrayed) = array_form(f) {
            forms.push(arrayed);
        }
        if let Some(b) = buffer_form(f) {
            forms.push((b.params, b.ret, b.java));
        }
        for (params, ret, java) in forms {
            let sig: Vec<String> = params.iter().map(|(p, t)| format!("{}: {}", kotlin_name(p), t.kotlin())).collect();
            // A callback: the Kotlin function, in its Java interface.
            let args: Vec<String> = params
                .iter()
                .map(|(p, t)| match t {
                    Ty::Fn(a, _, n) => {
                        let xs: Vec<String> = (0..a.len()).map(|k| format!("a{k}")).collect();
                        if xs.is_empty() {
                            format!("{n} {{ {}() }}", kotlin_name(p))
                        } else {
                            format!("{n} {{ {} -> {}({}) }}", xs.join(", "), kotlin_name(p), xs.join(", "))
                        }
                    }
                    _ => kotlin_name(p),
                })
                .collect();
            if !seen.insert(format!("{java}({})", params.iter().map(|(_, t)| t.kotlin()).collect::<Vec<_>>().join(",")))
            {
                continue;
            }
            let call = format!("{class}.{java}({})", args.join(", "));
            let name = kotlin_name(&java);
            s.push_str(&format!("\n/** `{}` of the Dovy library `{lib}`. */\n", f.name));
            if f.result {
                let body = if ret == Ty::Unit {
                    format!("{call}\n        Result.success(Unit)")
                } else {
                    format!("Result.success({call})")
                };
                s.push_str(&format!(
                    "fun {name}({}): Result<{}> =\n    try {{\n        {body}\n    }} catch (e: {class}Exception) {{\n        Result.failure(e)\n    }}\n",
                    sig.join(", "),
                    ret.kotlin()
                ));
            } else {
                s.push_str(&format!("fun {name}({}): {} = {call}\n", sig.join(", "), ret.kotlin()));
            }
        }
    }
    s
}

/// The array form of a function, as [`java_methods`] writes it: the same
/// function with Java's primitive arrays for lists of numbers.
fn array_form(f: &Fun) -> Option<(Vec<(String, Ty)>, Ty, String)> {
    let params: Vec<(String, Ty)> =
        f.params.iter().map(|(p, t)| (p.clone(), as_array(t).unwrap_or_else(|| t.clone()))).collect();
    let ret = as_array(&f.ret);
    let changed = params.iter().zip(&f.params).any(|(a, b)| a.1 != b.1);
    if !changed && ret.is_none() {
        return None;
    }
    let java = if ret.is_some() { format!("{}Array", f.java) } else { f.java.clone() };
    Some((params, ret.unwrap_or_else(|| f.ret.clone()), java))
}

/// A read for a nullable's inner type, boxed for the conditional.
fn boxed_read(t: &Ty, native: &str) -> String {
    match t {
        Ty::Prim(_) => format!("({}) {}", t.java(true), java_read(t, native)),
        _ => java_read(t, native),
    }
}

/// Where the wire classes of [`NATIVE`] start, which the JNI template shares.
const WIRE_START: &str = "    /** Closes the Dovy objects Java no longer reaches";

/// The JNI glue of a Java library in C: one native, `callNative(index,
/// args, size)` of `<Class>Native`, which copies the arguments out of the
/// Java array, calls the library's function `index` on this thread's stack
/// (the function runs on a fiber of Dovy's while it waits), and gives the
/// answer back as a Java array. Every JNI call is made here, on the Java
/// thread.
fn jni_glue(lib: &str, group: &str, artifact: &str, count: usize) -> String {
    let lib_c = c_ident(lib);
    let class = format!("{}Native", class_name(artifact));
    let pkg = java_package(group, artifact);
    let mangle = |s: &str| s.replace('_', "_1");
    let name = format!("Java_{}_{}_callNative", mangle(&pkg).replace('.', "_"), mangle(&class));
    let mut c = format!(
        "/* The JNI glue of the Dovy library `{lib}` (chapter 15.5), generated by `dovy`. Do not edit. */\n#include <jni.h>\n#include <stdint.h>\n#include <stdlib.h>\n#include <string.h>\n\n"
    );
    for i in 0..count {
        c.push_str(&format!("extern uint8_t *dovy_java_{lib_c}_{i}(uint8_t *input, int64_t length);\n"));
    }
    c.push_str(&format!("extern void dovy_java_{lib_c}_free(uint8_t *answer);\n"));
    c.push_str(&format!("extern void dovy_java_{lib_c}_dispatch(uint8_t *(*f)(int64_t, uint8_t *, int64_t));\n\n"));
    // Callbacks: Dovy calls `dispatch_c` on a thread of its own, attached
    // to the JVM for the call (as a daemon, and left attached), which calls
    // the static `dispatch(long, byte[])` of the class.
    c.push_str(
        "static JavaVM *VM;\nstatic jclass CLASS;\nstatic jmethodID DISPATCH;\n\nstatic uint8_t *dispatch_c(int64_t id, uint8_t *input, int64_t length) {\n    JNIEnv *env = NULL;\n    if ((*VM)->GetEnv(VM, (void *)&env, JNI_VERSION_1_6) != JNI_OK) {\n        if ((*VM)->AttachCurrentThreadAsDaemon(VM, (void *)&env, NULL) != JNI_OK) {\n            return NULL;\n        }\n    }\n    jbyteArray args = (*env)->NewByteArray(env, (jsize)length);\n    if (args == NULL) {\n        (*env)->ExceptionClear(env);\n        return NULL;\n    }\n    (*env)->SetByteArrayRegion(env, args, 0, (jsize)length, (const jbyte *)input);\n    jbyteArray got = (jbyteArray)(*env)->CallStaticObjectMethod(env, CLASS, DISPATCH, (jlong)id, args);\n    (*env)->DeleteLocalRef(env, args);\n    if ((*env)->ExceptionCheck(env) || got == NULL) {\n        (*env)->ExceptionClear(env);\n        return NULL;\n    }\n    jsize n = (*env)->GetArrayLength(env, got);\n    uint8_t *out = malloc(n > 0 ? (size_t)n : 1);\n    if (out != NULL) {\n        (*env)->GetByteArrayRegion(env, got, 0, n, (jbyte *)out);\n    }\n    (*env)->DeleteLocalRef(env, got);\n    return out;\n}\n\n",
    );
    c.push_str("typedef uint8_t *(*Function)(uint8_t *, int64_t);\n\n");
    let fns: Vec<String> = (0..count).map(|i| format!("dovy_java_{lib_c}_{i}")).collect();
    c.push_str(&format!(
        "static const Function FUNCTIONS[] = {{{}}};\n\n",
        if fns.is_empty() { "0".to_string() } else { fns.join(", ") }
    ));
    let address = format!("Java_{}_{}_bufferAddress", mangle(&pkg).replace('.', "_"), mangle(&class));
    c.push_str(&format!(
        "JNIEXPORT jlong JNICALL {address}(JNIEnv *env, jclass cls, jobject buffer) {{\n    (void)cls;\n    return (jlong)(intptr_t)(*env)->GetDirectBufferAddress(env, buffer);\n}}\n\n"
    ));
    c.push_str(&format!(
        "JNIEXPORT jbyteArray JNICALL {name}(JNIEnv *env, jclass cls, jint index, jbyteArray args, jint size) {{\n    if (index < 0 || index >= {count} || size < 0) {{\n        return NULL;\n    }}\n    if (DISPATCH == NULL) {{\n        (*env)->GetJavaVM(env, &VM);\n        CLASS = (jclass)(*env)->NewGlobalRef(env, cls);\n        DISPATCH = (*env)->GetStaticMethodID(env, cls, \"dispatch\", \"(J[B)[B\");\n        dovy_java_{lib_c}_dispatch(dispatch_c);\n    }}\n    uint8_t *input = malloc(size > 0 ? (size_t)size : 1);\n    if (input == NULL) {{\n        return NULL;\n    }}\n    (*env)->GetByteArrayRegion(env, args, 0, size, (jbyte *)input);\n    uint8_t *answer = FUNCTIONS[index](input, size);\n    free(input);\n    if (answer == NULL) {{\n        return NULL;\n    }}\n    int64_t n;\n    memcpy(&n, answer, 8);\n    jbyteArray out = (*env)->NewByteArray(env, (jsize)n);\n    if (out != NULL) {{\n        (*env)->SetByteArrayRegion(env, out, 0, (jsize)n, (const jbyte *)answer);\n    }}\n    dovy_java_{lib_c}_free(answer);\n    return out;\n}}\n"
    ));
    c
}

/// The loading and the call of [`NATIVE`] through JNI, for a release below
/// 22 and Android; the wire classes follow.
const NATIVE_JNI: &str = r#"import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileAlreadyExistsException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.zip.CRC32;

/** Loads the native library of `%LIB%` and its JNI glue and calls its functions. */
final class %NATIVE% {
    private %NATIVE%() {}

    private static final int FUNCTIONS = %COUNT%;

    static {
        String given = System.getProperty("dovy.library.%ARTIFACT%");
        if (given != null) {
            // The library, and its glue in the same directory.
            Path lib = java.nio.file.Paths.get(given);
            System.load(lib.toAbsolutePath().toString());
            System.load(lib.toAbsolutePath().resolveSibling(System.mapLibraryName("%LIB%_jni")).toString());
        } else if (System.getProperty("java.vm.name", "").contains("Dalvik")) {
            // Android: the app's own libraries, from its lib/<abi> folder.
            System.loadLibrary("%LIB%");
            System.loadLibrary("%LIB%_jni");
        } else {
            Path dir = extract();
            System.load(dir.resolve(System.mapLibraryName("%LIB%")).toString());
            System.load(dir.resolve(System.mapLibraryName("%LIB%_jni")).toString());
        }
    }

    /** The glue: the address of the direct buffer `b`, from its start. */
    private static native long bufferAddress(ByteBuffer b);

    /** The address of the next byte of the direct buffer `b`. */
    static long address(ByteBuffer b) {
        return bufferAddress(b) + b.position();
    }

    /** The system and processor, as Dovy names its targets: `linux-x64`. */
    static String target() {
        String os = System.getProperty("os.name", "").toLowerCase(java.util.Locale.ROOT);
        String arch = System.getProperty("os.arch", "").toLowerCase(java.util.Locale.ROOT);
        String o = os.startsWith("mac") || os.startsWith("darwin") ? "macos" : os.startsWith("windows") ? "windows" : "linux";
        String a = arch.equals("aarch64") || arch.equals("arm64") ? "arm64" : "x64";
        return o + "-" + a;
    }

    private static byte[] resource(String file) {
        String resource = "/META-INF/native/" + target() + "/" + file;
        if (%NATIVE%.class.getResource(resource) == null) {
            // A build for windows-x64-gnu, under its own name.
            resource = "/META-INF/native/" + target() + "-gnu/" + file;
        }
        try (InputStream in = %NATIVE%.class.getResourceAsStream(resource)) {
            if (in == null) {
                throw new UnsatisfiedLinkError("%ARTIFACT% %VERSION% has no native library for " + target());
            }
            return in.readAllBytes();
        } catch (IOException e) {
            throw new UnsatisfiedLinkError("cannot read the native library of %ARTIFACT%: " + e);
        }
    }

    /**
     * The jar's native library and its glue for this machine, extracted once into a cache directory named by the
     * library's checksum, which the glue finds its library beside.
     */
    private static Path extract() {
        String file = System.mapLibraryName("%LIB%");
        String glue = System.mapLibraryName("%LIB%_jni");
        byte[] bytes = resource(file);
        byte[] glueBytes = resource(glue);
        CRC32 crc = new CRC32();
        crc.update(bytes);
        crc.update(glueBytes);
        String base = System.getProperty("dovy.cache");
        Path root = base != null ? java.nio.file.Paths.get(base) : java.nio.file.Paths.get(System.getProperty("java.io.tmpdir"), "dovy-java-" + System.getProperty("user.name", "user"));
        Path dir = root.resolve("%ARTIFACT%-%VERSION%-jni-" + Long.toHexString(crc.getValue()));
        try {
            Files.createDirectories(dir);
            write(dir, file, bytes);
            write(dir, glue, glueBytes);
        } catch (IOException e) {
            throw new UnsatisfiedLinkError("cannot extract the native library of %ARTIFACT% to " + dir + ": " + e);
        }
        return dir;
    }

    private static void write(Path dir, String file, byte[] bytes) throws IOException {
        Path path = dir.resolve(file);
        if (Files.isRegularFile(path) && Files.size(path) == bytes.length) {
            return;
        }
        Path part = Files.createTempFile(dir, file, ".part");
        Files.write(part, bytes);
        try {
            Files.move(part, path, StandardCopyOption.ATOMIC_MOVE);
        } catch (FileAlreadyExistsException e) {
            Files.deleteIfExists(part);
        }
    }

    /** The glue (lib%LIB%_jni): calls function `index` with `size` bytes of `args`; the answer, or null. */
    private static native byte[] callNative(int index, byte[] args, int size);

    /** Calls function `index` with the arguments written in `w`; a failure throws `%CLASS%Failure`. */
    static In call(int index, Out w) {
        if (index < 0 || index >= FUNCTIONS) {
            throw new %CLASS%Failure("no function " + index + " in %LIB%");
        }
        byte[] answer = callNative(index, w.buf, w.size);
        if (answer == null) {
            throw new %CLASS%Failure("the Dovy function gave no answer");
        }
        In r = new In(answer);
        r.at = 8;
        r.status = r.getU8();
        if (r.status == 2) {
            throw new %CLASS%Failure(r.getString());
        }
        return r;
    }

"#;

/// The class that loads the native library and calls it, with the wire
/// format's reader and writer.
const NATIVE: &str = r#"import java.io.IOException;
import java.io.InputStream;
import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.SymbolLookup;
import java.lang.foreign.ValueLayout;
import java.lang.invoke.MethodHandle;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileAlreadyExistsException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.zip.CRC32;

/** Loads the native library of `%LIB%` from the jar and calls its functions. */
final class %NATIVE% {
    private %NATIVE%() {}

    private static final String[] SYMBOLS = {%SYMBOLS%};
    private static final MethodHandle[] HANDLES = new MethodHandle[SYMBOLS.length];
    private static final MethodHandle FREE;

    static {
        SymbolLookup lib = SymbolLookup.libraryLookup(library(), Arena.global());
        Linker linker = Linker.nativeLinker();
        FunctionDescriptor call = FunctionDescriptor.of(ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.JAVA_LONG);
        for (int i = 0; i < SYMBOLS.length; i++) {
            HANDLES[i] = linker.downcallHandle(find(lib, SYMBOLS[i]), call);
        }
        FREE = linker.downcallHandle(find(lib, "dovy_java_%LIBC%_free"), FunctionDescriptor.ofVoid(ValueLayout.ADDRESS));
        // Callbacks: Dovy calls them through an upcall stub of `upcall`, and the answer is a buffer of `malloc`.
        MALLOC = linker.downcallHandle(linker.defaultLookup().find("malloc").orElseThrow(),
                FunctionDescriptor.of(ValueLayout.ADDRESS, ValueLayout.JAVA_LONG));
        try {
            MethodHandle up = java.lang.invoke.MethodHandles.lookup().findStatic(%NATIVE%.class, "upcall",
                    java.lang.invoke.MethodType.methodType(MemorySegment.class, long.class, MemorySegment.class, long.class));
            MemorySegment stub = linker.upcallStub(up,
                    FunctionDescriptor.of(ValueLayout.ADDRESS, ValueLayout.JAVA_LONG, ValueLayout.ADDRESS, ValueLayout.JAVA_LONG), Arena.global());
            MethodHandle install = linker.downcallHandle(find(lib, "dovy_java_%LIBC%_dispatch"), FunctionDescriptor.ofVoid(ValueLayout.ADDRESS));
            install.invokeExact(stub);
        } catch (Throwable t) {
            throw new ExceptionInInitializerError(t);
        }
    }

    private static final MethodHandle MALLOC;

    /** The upcall Dovy calls a callback through: `dispatch`, its answer copied to a buffer of `malloc`. */
    private static MemorySegment upcall(long id, MemorySegment input, long length) {
        try {
            byte[] answer = dispatch(id, input.reinterpret(length).toArray(ValueLayout.JAVA_BYTE));
            MemorySegment out = ((MemorySegment) MALLOC.invokeExact((long) answer.length)).reinterpret(answer.length);
            MemorySegment.copy(answer, 0, out, ValueLayout.JAVA_BYTE, 0, answer.length);
            return out;
        } catch (Throwable t) {
            return MemorySegment.NULL;
        }
    }

    private static MemorySegment find(SymbolLookup lib, String name) {
        return lib.find(name).orElseThrow(() -> new UnsatisfiedLinkError("the native library of %LIB% has no " + name));
    }

    /** The address of the next byte of the direct buffer `b`. */
    static long address(ByteBuffer b) {
        return MemorySegment.ofBuffer(b).address();
    }

    /** The system and processor, as Dovy names its targets: `linux-x64`. */
    static String target() {
        String os = System.getProperty("os.name", "").toLowerCase(java.util.Locale.ROOT);
        String arch = System.getProperty("os.arch", "").toLowerCase(java.util.Locale.ROOT);
        String o = os.startsWith("mac") || os.startsWith("darwin") ? "macos" : os.startsWith("windows") ? "windows" : "linux";
        String a = arch.equals("aarch64") || arch.equals("arm64") ? "arm64" : "x64";
        return o + "-" + a;
    }

    /**
     * The native library: the file the system property `dovy.library.%ARTIFACT%` names, else the jar's copy for
     * this machine, extracted once into a cache directory named by its checksum.
     */
    private static Path library() {
        String given = System.getProperty("dovy.library.%ARTIFACT%");
        if (given != null) {
            return Path.of(given);
        }
        String file = System.mapLibraryName("%LIB%");
        String resource = "/META-INF/native/" + target() + "/" + file;
        if (%NATIVE%.class.getResource(resource) == null) {
            // A build for windows-x64-gnu, under its own name.
            resource = "/META-INF/native/" + target() + "-gnu/" + file;
        }
        byte[] bytes;
        try (InputStream in = %NATIVE%.class.getResourceAsStream(resource)) {
            if (in == null) {
                throw new UnsatisfiedLinkError("%ARTIFACT% %VERSION% has no native library for " + target());
            }
            bytes = in.readAllBytes();
        } catch (IOException e) {
            throw new UnsatisfiedLinkError("cannot read the native library of %ARTIFACT%: " + e);
        }
        CRC32 crc = new CRC32();
        crc.update(bytes);
        String base = System.getProperty("dovy.cache");
        Path root = base != null ? Path.of(base) : Path.of(System.getProperty("java.io.tmpdir"), "dovy-java-" + System.getProperty("user.name", "user"));
        Path dir = root.resolve("%ARTIFACT%-%VERSION%-" + Long.toHexString(crc.getValue()));
        Path path = dir.resolve(file);
        try {
            if (Files.isRegularFile(path) && Files.size(path) == bytes.length) {
                return path;
            }
            Files.createDirectories(dir);
            Path part = Files.createTempFile(dir, file, ".part");
            Files.write(part, bytes);
            try {
                Files.move(part, path, StandardCopyOption.ATOMIC_MOVE);
            } catch (FileAlreadyExistsException e) {
                Files.deleteIfExists(part);
            }
        } catch (IOException e) {
            throw new UnsatisfiedLinkError("cannot extract the native library of %ARTIFACT% to " + dir + ": " + e);
        }
        return path;
    }

    /** Calls function `index` with the arguments written in `w`; a failure throws `%CLASS%Failure`. */
    static In call(int index, Out w) {
        byte[] answer;
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment args = arena.allocate(Math.max(1, w.size));
            MemorySegment.copy(w.buf, 0, args, ValueLayout.JAVA_BYTE, 0, w.size);
            MemorySegment got = (MemorySegment) HANDLES[index].invokeExact(args, (long) w.size);
            if (got.address() == 0) {
                throw new %CLASS%Failure("the Dovy function gave no answer");
            }
            long n = got.reinterpret(8).get(ValueLayout.JAVA_LONG_UNALIGNED, 0);
            answer = got.reinterpret(n).toArray(ValueLayout.JAVA_BYTE);
            FREE.invokeExact(got);
        } catch (RuntimeException | Error e) {
            throw e;
        } catch (Throwable t) {
            throw new %CLASS%Failure("calling %LIB% failed: " + t, t);
        }
        In r = new In(answer);
        r.at = 8;
        r.status = r.getU8();
        if (r.status == 2) {
            throw new %CLASS%Failure(r.getString());
        }
        return r;
    }

    /** Closes the Dovy objects Java no longer reaches, made with the first one. */
    static final class Cleaning {
        static final java.lang.ref.Cleaner CLEANER = java.lang.ref.Cleaner.create();
    }

    /** A Dovy answer, read in order. */
    static final class In {
        private final ByteBuffer b;
        int at;
        int status;

        In(byte[] bytes) {
            b = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN);
        }

        long getInt() {
            long v = b.getLong(at);
            at += 8;
            return v;
        }

        long getI64() { return getInt(); }
        long getU64() { return getInt(); }
        int getI32() { int v = b.getInt(at); at += 4; return v; }
        long getU32() { return getI32() & 0xFFFFFFFFL; }
        short getI16() { short v = b.getShort(at); at += 2; return v; }
        int getU16() { return getI16() & 0xFFFF; }
        byte getI8() { return b.get(at++); }
        short getU8() { return (short) (getI8() & 0xFF); }
        boolean getBool() { return getI8() != 0; }
        int getChar() { return getI32(); }
        double getF64() { return Double.longBitsToDouble(getInt()); }
        float getF32() { return Float.intBitsToFloat(getI32()); }
        boolean has() { return getBool(); }
        int count() { return getI32(); }

        byte[] getBytes() {
            int n = getI32();
            byte[] out = new byte[n];
            System.arraycopy(b.array(), at, out, 0, n);
            at += n;
            return out;
        }

        String getString() {
            return new String(getBytes(), StandardCharsets.UTF_8);
        }

        private ByteBuffer block(int bytes) {
            ByteBuffer d = b.duplicate().order(ByteOrder.LITTLE_ENDIAN);
            d.position(at);
            at += bytes;
            return d;
        }

        long[] getLongs() { long[] v = new long[count()]; block(v.length * 8).asLongBuffer().get(v); return v; }
        int[] getInts() { int[] v = new int[count()]; block(v.length * 4).asIntBuffer().get(v); return v; }
        short[] getShorts() { short[] v = new short[count()]; block(v.length * 2).asShortBuffer().get(v); return v; }
        double[] getDoubles() { double[] v = new double[count()]; block(v.length * 8).asDoubleBuffer().get(v); return v; }
        float[] getFloats() { float[] v = new float[count()]; block(v.length * 4).asFloatBuffer().get(v); return v; }
    }

    /** The arguments of a call, written in order. */
    static final class Out {
        byte[] buf = new byte[64];
        int size;

        private ByteBuffer room(int n) {
            if (size + n > buf.length) {
                buf = java.util.Arrays.copyOf(buf, Math.max(buf.length * 2, size + n));
            }
            ByteBuffer b = ByteBuffer.wrap(buf, size, n).order(ByteOrder.LITTLE_ENDIAN);
            size += n;
            return b;
        }

        void putInt(long v) { room(8).putLong(v); }
        void putI64(long v) { putInt(v); }
        void putU64(long v) { putInt(v); }
        void putI32(int v) { room(4).putInt(v); }
        void putU32(long v) { putI32((int) v); }
        void putI16(short v) { room(2).putShort(v); }
        void putU16(int v) { putI16((short) v); }
        void putI8(byte v) { room(1).put(v); }
        void putU8(short v) { putI8((byte) v); }
        void putBool(boolean v) { putI8((byte) (v ? 1 : 0)); }
        void putChar(int v) { putI32(v); }
        void putF64(double v) { putInt(Double.doubleToRawLongBits(v)); }
        void putF32(float v) { putI32(Float.floatToRawIntBits(v)); }
        void has(boolean v) { putBool(v); }
        void count(int n) { putI32(n); }

        void putBytes(byte[] v) {
            putI32(v.length);
            room(v.length).put(v);
        }

        void putString(String v) {
            putBytes(v.getBytes(StandardCharsets.UTF_8));
        }

        /** `Bytes` from a buffer, its remaining bytes: a direct one by its address, read in place. */
        void putBuffer(ByteBuffer v) {
            if (v.isDirect()) {
                putI32(-1);
                putInt(address(v));
                putInt(v.remaining());
            } else {
                byte[] a = new byte[v.remaining()];
                v.duplicate().get(a);
                putBytes(a);
            }
        }

        void putLongs(long[] v) { count(v.length); room(v.length * 8).asLongBuffer().put(v); }
        void putInts(int[] v) { count(v.length); room(v.length * 4).asIntBuffer().put(v); }
        void putShorts(short[] v) { count(v.length); room(v.length * 2).asShortBuffer().put(v); }
        void putDoubles(double[] v) { count(v.length); room(v.length * 8).asDoubleBuffer().put(v); }
        void putFloats(float[] v) { count(v.length); room(v.length * 4).asFloatBuffer().put(v); }
    }

    /** What runs a callback of a call on its arguments, writing its result. */
    interface Adapter<T> {
        void run(T f, In r, Out w);
    }

    /** A callback Java passed, with the call that passed it. */
    private static final class Entry {
        final Callbacks owner;
        final java.util.function.BiConsumer<In, Out> run;

        Entry(Callbacks owner, java.util.function.BiConsumer<In, Out> run) {
            this.owner = owner;
            this.run = run;
        }
    }

    private static final java.util.concurrent.ConcurrentHashMap<Long, Entry> CALLBACKS = new java.util.concurrent.ConcurrentHashMap<>();
    private static final java.util.concurrent.atomic.AtomicLong NEXT_CALLBACK = new java.util.concurrent.atomic.AtomicLong(1);

    /** The callbacks one call passed, by their ids, forgotten when it returns; what one of them threw. */
    static final class Callbacks implements AutoCloseable {
        private final java.util.ArrayList<Long> ids = new java.util.ArrayList<>();
        private volatile Throwable thrown;

        <T> long add(T f, Adapter<T> adapter) {
            long id = NEXT_CALLBACK.getAndIncrement();
            CALLBACKS.put(id, new Entry(this, (r, w) -> adapter.run(f, r, w)));
            ids.add(id);
            return id;
        }

        /** What to throw for the call's failure `e`: what a callback threw, else `e`. */
        RuntimeException rethrow(%CLASS%Failure e) {
            Throwable t = thrown;
            if (t instanceof RuntimeException) {
                return (RuntimeException) t;
            }
            if (t instanceof Error) {
                throw (Error) t;
            }
            return t != null ? new %CLASS%Failure("a callback threw " + t, t) : e;
        }

        @Override
        public void close() {
            for (Long id : ids) {
                CALLBACKS.remove(id);
            }
        }
    }

    /**
     * Runs callback `id` on `args`, for the Dovy side: the answer starts with its length (8 bytes) and a status, 0
     * then the result, or 1 then the text of what the callback threw, or of why it cannot run.
     */
    static byte[] dispatch(long id, byte[] args) {
        Out w = new Out();
        w.putInt(0);
        w.putU8((short) 0);
        Entry e = CALLBACKS.get(id);
        try {
            if (e == null) {
                throw new IllegalStateException("this callback's call has returned");
            }
            e.run.accept(new In(args), w);
        } catch (Throwable t) {
            if (e != null) {
                e.owner.thrown = t;
            }
            w = new Out();
            w.putInt(0);
            w.putU8((short) 1);
            w.putString(String.valueOf(t));
        }
        byte[] out = java.util.Arrays.copyOf(w.buf, w.size);
        ByteBuffer.wrap(out).order(ByteOrder.LITTLE_ENDIAN).putLong(0, w.size);
        return out;
    }

%HELPERS%}
"#;

/// The JDK's `bin` directory: `DOVY_JAVA_HOME`, else `JAVA_HOME`, else
/// the one of `javac` on the PATH; it must compile for `release`: 22 or
/// newer for the Foreign Function and Memory API, 17 or newer through JNI.
pub fn jdk_bin(release: u32) -> Result<PathBuf, String> {
    let home = std::env::var_os("DOVY_JAVA_HOME").or_else(|| std::env::var_os("JAVA_HOME"));
    let javac = match &home {
        Some(h) => PathBuf::from(h).join("bin").join(if cfg!(windows) { "javac.exe" } else { "javac" }),
        None => PathBuf::from("javac"),
    };
    let out = Command::new(&javac).arg("-version").output().map_err(|e| {
        format!(
            "a Java library needs a JDK {} or newer, and `{}` could not be run ({e}); install one, or set JAVA_HOME",
            release.max(17),
            javac.display()
        )
    })?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let major = text
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.split(['.', '-', '+']).next())
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);
    if major < release {
        return Err(format!(
            "a Java library for release {release} needs a JDK {release} or newer; `{}` is {}; set JAVA_HOME to a newer one",
            javac.display(),
            text.trim()
        ));
    }
    Ok(javac.parent().map(Path::to_path_buf).unwrap_or_default())
}

pub fn tool(bin: &Path, name: &str) -> PathBuf {
    if bin.as_os_str().is_empty() {
        PathBuf::from(name)
    } else {
        bin.join(if cfg!(windows) { format!("{name}.exe") } else { name.to_string() })
    }
}

/// The `pom.xml` of the jar.
fn pom(lib: &JavaLib, name: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<project xmlns=\"http://maven.apache.org/POM/4.0.0\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"http://maven.apache.org/POM/4.0.0 https://maven.apache.org/xsd/maven-4.0.0.xsd\">\n  <modelVersion>4.0.0</modelVersion>\n  <groupId>{}</groupId>\n  <artifactId>{}</artifactId>\n  <version>{}</version>\n  <packaging>jar</packaging>\n  <name>{name}</name>\n  <description>{}</description>\n{}  <properties>\n    <maven.compiler.release>{}</maven.compiler.release>\n  </properties>\n</project>\n",
        lib.group,
        lib.artifact,
        lib.version,
        lib.about.description.clone().unwrap_or_else(|| format!(
            "The Dovy library {name}, called through {}.",
            if lib.jni.is_some() { "JNI" } else { "the Foreign Function and Memory API" }
        )),
        lib.about.elements,
        lib.release
    )
}

/// Build the jar: the Java sources compiled for the release, each target's
/// native files (the library, and its JNI glue) under
/// `META-INF/native/<target>/`, and the pom, at
/// `<out>/java/<artifact>-<version>.jar` with the pom beside it.
pub fn build_jar(
    lib: &JavaLib,
    name: &str,
    natives: &[(String, Vec<PathBuf>)],
    out: &Path,
) -> Result<Vec<PathBuf>, String> {
    let bin = jdk_bin(lib.release)?;
    let dir = out.join("java");
    let src = dir.join("src");
    let classes = dir.join("classes");
    for d in [&src, &classes, &dir.join("kotlin")] {
        if d.exists() {
            std::fs::remove_dir_all(d).map_err(|e| format!("cannot clear {}: {e}", d.display()))?;
        }
    }
    let mut files = Vec::new();
    let mut kotlin = Vec::new();
    for (path, text) in &lib.sources {
        // The Kotlin interface goes to `<out>/java/kotlin/`, beside the jar.
        if let Some(kt) = path.strip_prefix("kotlin/") {
            let p = dir.join("kotlin").join(kt);
            std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| format!("cannot create {}: {e}", p.display()))?;
            std::fs::write(&p, text).map_err(|e| format!("cannot write {}: {e}", p.display()))?;
            kotlin.push(p);
            continue;
        }
        let p = src.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| format!("cannot create {}: {e}", src.display()))?;
        std::fs::write(&p, text).map_err(|e| format!("cannot write {}: {e}", p.display()))?;
        files.push(p);
    }
    let javac = tool(&bin, "javac");
    let done = Command::new(&javac)
        .args(["--release", &lib.release.to_string(), "-encoding", "UTF-8", "-nowarn", "-d"])
        .arg(&classes)
        .args(&files)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", javac.display()))?;
    if !done.status.success() {
        return Err(format!(
            "compiling the Java classes failed\n{}{}",
            String::from_utf8_lossy(&done.stdout),
            String::from_utf8_lossy(&done.stderr)
        ));
    }
    for (target, files) in natives {
        let native_dir = classes.join("META-INF").join("native").join(target);
        std::fs::create_dir_all(&native_dir).map_err(|e| format!("cannot create {}: {e}", native_dir.display()))?;
        for f in files {
            let file = f.file_name().ok_or("a native library has no name")?;
            std::fs::copy(f, native_dir.join(file)).map_err(|e| format!("cannot copy {}: {e}", f.display()))?;
        }
    }
    let pom_text = pom(lib, name);
    let maven = classes.join("META-INF").join("maven").join(&lib.group).join(&lib.artifact);
    std::fs::create_dir_all(&maven).map_err(|e| format!("cannot create {}: {e}", maven.display()))?;
    std::fs::write(maven.join("pom.xml"), &pom_text).map_err(|e| e.to_string())?;
    let jar = dir.join(format!("{}-{}.jar", lib.artifact, lib.version));
    let pom_file = dir.join(format!("{}-{}.pom", lib.artifact, lib.version));
    std::fs::write(&pom_file, &pom_text).map_err(|e| format!("cannot write {}: {e}", pom_file.display()))?;
    let _ = std::fs::remove_file(&jar);
    let jar_tool = tool(&bin, "jar");
    let done = Command::new(&jar_tool)
        .arg("--create")
        .arg("--file")
        .arg(&jar)
        .arg("-C")
        .arg(&classes)
        .arg(".")
        .output()
        .map_err(|e| format!("cannot run {}: {e}", jar_tool.display()))?;
    if !done.status.success() {
        return Err(format!("writing the jar failed\n{}", String::from_utf8_lossy(&done.stderr)));
    }
    let mut written = vec![jar, pom_file];
    written.extend(kotlin);
    Ok(written)
}

/// The Android ABI of a Dovy target: `android-arm64` is `arm64-v8a`.
pub fn android_abi(target: &str) -> &'static str {
    match target {
        "android-x64" => "x86_64",
        _ => "arm64-v8a",
    }
}

/// The Android library: `<out>/java/<artifact>-<version>.aar`, holding
/// the classes the jar holds (compiled by [`build_jar`] into
/// `<out>/java/classes`), each Android target's native files under
/// `jni/<abi>/`, a manifest, and the rule that keeps the classes JNI
/// binds to by name.
pub fn build_aar(lib: &JavaLib, natives: &[(String, Vec<PathBuf>)], out: &Path) -> Result<PathBuf, String> {
    let bin = jdk_bin(lib.release)?;
    let dir = out.join("java");
    let classes = dir.join("classes");
    let staging = dir.join("aar");
    if staging.exists() {
        std::fs::remove_dir_all(&staging).map_err(|e| format!("cannot clear {}: {e}", staging.display()))?;
    }
    std::fs::create_dir_all(&staging).map_err(|e| format!("cannot create {}: {e}", staging.display()))?;
    let pkg = java_package(&lib.group, &lib.artifact);
    let top = pkg.split('.').next().unwrap_or(&pkg).to_string();
    let jar_tool = tool(&bin, "jar");
    let classes_jar = staging.join("classes.jar");
    let done = Command::new(&jar_tool)
        .arg("--create")
        .arg("--file")
        .arg(&classes_jar)
        .arg("--no-manifest")
        .arg("-C")
        .arg(&classes)
        .arg(&top)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", jar_tool.display()))?;
    if !done.status.success() {
        return Err(format!("writing the AAR's classes failed\n{}", String::from_utf8_lossy(&done.stderr)));
    }
    let write = |path: PathBuf, text: String| -> Result<(), String> {
        std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
    };
    write(
        staging.join("AndroidManifest.xml"),
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\" package=\"{pkg}\">\n    <uses-sdk android:minSdkVersion=\"26\" />\n</manifest>\n"
        ),
    )?;
    write(staging.join("R.txt"), String::new())?;
    write(
        staging.join("proguard.txt"),
        format!(
            "# The Dovy library {}: JNI finds these classes and methods by name.\n-keep class {pkg}.** {{ *; }}\n",
            lib.artifact
        ),
    )?;
    for (target, files) in natives {
        let abi = staging.join("jni").join(android_abi(target));
        std::fs::create_dir_all(&abi).map_err(|e| format!("cannot create {}: {e}", abi.display()))?;
        for f in files {
            let name = f.file_name().ok_or("a native library has no name")?;
            std::fs::copy(f, abi.join(name)).map_err(|e| format!("cannot copy {}: {e}", f.display()))?;
        }
    }
    let aar = dir.join(format!("{}-{}.aar", lib.artifact, lib.version));
    let _ = std::fs::remove_file(&aar);
    let done = Command::new(&jar_tool)
        .arg("--create")
        .arg("--file")
        .arg(&aar)
        .arg("--no-manifest")
        .arg("-C")
        .arg(&staging)
        .arg(".")
        .output()
        .map_err(|e| format!("cannot run {}: {e}", jar_tool.display()))?;
    if !done.status.success() {
        return Err(format!("writing the AAR failed\n{}", String::from_utf8_lossy(&done.stderr)));
    }
    Ok(aar)
}

/// The native files of the Java library for the other target `target`:
/// this dovy builds them there (`dovy build --target`, with only the C
/// library and its JNI glue), and they are read from its output.
pub fn cross_natives(root: &Path, target: &str, release: bool, name: &str) -> Result<Vec<PathBuf>, String> {
    let (triple, _) = crate::targets::resolve(target)?;
    let exe = std::env::current_exe().map_err(|e| format!("cannot find dovy itself: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg("build").arg("--target").arg(target).current_dir(root).env("DOVY_JAVA_NATIVE_ONLY", "1");
    if release {
        cmd.arg("--release");
    }
    let done = cmd.output().map_err(|e| format!("cannot build for {target}: {e}"))?;
    if !done.status.success() {
        return Err(format!(
            "building the Java library's native library for {target} failed\n{}",
            String::from_utf8_lossy(&done.stderr).trim_end()
        ));
    }
    let dir = root.join("target").join(target).join(if release { "release" } else { "dev" });
    let (lib, glue) = if triple.contains("apple") {
        (format!("lib{name}.dylib"), format!("lib{name}_jni.dylib"))
    } else if triple.contains("windows") {
        (format!("{name}.dll"), format!("{name}_jni.dll"))
    } else {
        (format!("lib{name}.so"), format!("lib{name}_jni.so"))
    };
    let mut out = vec![dir.join(&lib)];
    if !out[0].is_file() {
        return Err(format!("building for {target} wrote no {}", out[0].display()));
    }
    if dir.join(&glue).is_file() {
        out.push(dir.join(glue));
    }
    Ok(out)
}

/// The `jni_md.h` of Windows (`windows`) or of the other systems: the
/// calling convention and the integer types JNI's own header builds on.
pub fn jni_md(windows: bool) -> &'static str {
    if windows {
        "#ifndef _JAVASOFT_JNI_MD_H_\n#define _JAVASOFT_JNI_MD_H_\n#define JNIEXPORT __declspec(dllexport)\n#define JNIIMPORT __declspec(dllimport)\n#define JNICALL __stdcall\ntypedef int jint;\ntypedef long long jlong;\ntypedef signed char jbyte;\n#endif\n"
    } else {
        "#ifndef _JAVASOFT_JNI_MD_H_\n#define _JAVASOFT_JNI_MD_H_\n#define JNIEXPORT __attribute__((visibility(\"default\")))\n#define JNIIMPORT __attribute__((visibility(\"default\")))\n#define JNICALL\ntypedef int jint;\n#ifdef _LP64\ntypedef long jlong;\n#else\ntypedef long long jlong;\n#endif\ntypedef signed char jbyte;\n#endif\n"
    }
}

/// The JNI glue `c` built into `lib<name>_jni` beside the library
/// `native`, which it links to and finds in its own directory, with the
/// target's C compiler and the JDK's headers (the NDK's own for Android).
pub fn jni_library(c: &str, name: &str, native: &Path, bin: &Path, dir: &Path) -> Result<PathBuf, String> {
    let tc = crate::toolchain::current()?;
    let triple = tc.triple.clone();
    let source = dir.join(format!("{name}_jni.c"));
    std::fs::write(&source, c).map_err(|e| format!("cannot write {}: {e}", source.display()))?;
    let lib_dir = native.parent().ok_or("the native library has no directory")?;
    let apple = triple.contains("apple");
    let windows = triple.contains("windows");
    let file = if apple {
        format!("lib{name}_jni.dylib")
    } else if windows {
        format!("{name}_jni.dll")
    } else {
        format!("lib{name}_jni.so")
    };
    let out = lib_dir.join(&file);
    // With Microsoft's toolchain the library beside is a DLL of its
    // conventions, which only its own compiler links to.
    let msvc = crate::targets::msvc(&triple);
    let mut cmd = if msvc { crate::clib::find_msvc_tool(&triple, "cl.exe")? } else { tc.linker() };
    if !crate::targets::android(&triple) {
        let include = bin.parent().map(|h| h.join("include")).unwrap_or_else(|| PathBuf::from("include"));
        let os = if apple {
            "darwin"
        } else if windows {
            "win32"
        } else {
            "linux"
        };
        cmd.arg(format!("-I{}", include.display())).arg(format!("-I{}", include.join(os).display()));
        // A JDK has only its own system's `jni_md.h`: for another system's
        // glue (a Linux JDK building for Windows), the target's is written.
        if !include.join(os).join("jni_md.h").is_file() {
            let own = dir.join(format!("jni-{os}"));
            std::fs::create_dir_all(&own).map_err(|e| format!("cannot create {}: {e}", own.display()))?;
            std::fs::write(own.join("jni_md.h"), jni_md(windows))
                .map_err(|e| format!("cannot write {}: {e}", own.display()))?;
            cmd.arg(format!("-I{}", own.display()));
        }
    }
    if msvc {
        // The import library, `<name>.dll.lib`: `<name>.lib` is the static
        // one. The glue's own import library is of no use to anyone.
        cmd.args(["/nologo", "/LD", "/O2", "/MD"])
            .arg(&source)
            .arg(format!("/Fo{}", dir.join(format!("{name}_jni.obj")).display()))
            .arg("/link")
            .arg(format!("/OUT:{}", out.display()))
            .arg(format!("/IMPLIB:{}", dir.join(format!("{name}_jni.lib")).display()))
            .arg(lib_dir.join(format!("{name}.dll.lib")));
    } else if apple {
        cmd.arg("-dynamiclib").arg(format!("-Wl,-install_name,@rpath/{file}")).arg("-Wl,-rpath,@loader_path");
    } else {
        cmd.arg("-shared").arg("-fPIC");
        if !windows {
            cmd.arg("-Wl,-rpath,$ORIGIN");
        }
    }
    if !msvc {
        cmd.arg("-O2")
            .arg(&source)
            .arg(format!("-L{}", lib_dir.display()))
            .arg(format!("-l{name}"))
            .arg("-o")
            .arg(&out);
    }
    let done = cmd.output().map_err(|e| format!("cannot run the C compiler for the JNI glue: {e}"))?;
    if !done.status.success() {
        return Err(format!(
            "building the JNI glue of the Java library failed\n{}{}",
            String::from_utf8_lossy(&done.stdout),
            String::from_utf8_lossy(&done.stderr)
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_java() {
        assert_eq!(class_name("textkit"), "Textkit");
        assert_eq!(class_name("text-kit"), "TextKit");
        assert_eq!(class_name("3d"), "Lib3d");
        assert_eq!(java_package("com.acme", "text-kit"), "com.acme.textkit");
        assert_eq!(java_package("org.int", "x"), "org._int.x");
        assert_eq!(java_name("default"), "default_");
    }
}
