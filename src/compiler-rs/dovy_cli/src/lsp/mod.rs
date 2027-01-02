// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy lsp`: the Language Server Protocol for editors (chapter 18.5).
//!
//! The server reads JSON-RPC messages framed by `Content-Length` on
//! standard input and answers on standard output. Each project the editor
//! opens a file of is loaded as `dovy check` loads it, and checked by one
//! incremental session (chapter 21.3) with the editor's unsaved texts in
//! place of the files': an edit re-checks only the bodies it affects, and
//! the server never disagrees with a build.
//!
//! Messages are handled in the order they come. The ones waiting when the
//! server is done with one are taken together: a burst of edits costs one
//! check, and every request is answered from the check of the texts the
//! editor had sent before it. A program that takes long to check is checked
//! on another thread: completion answers from what the last check knew,
//! moved to where the text is now, and the rest waits.

pub mod actions;
pub mod analysis;
mod completion;
mod create;
mod known;
mod lines;
mod migrated;
mod names;
mod packages;
mod proofs;
mod ranges;
pub mod trial;

use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};

use dovy_syntax::{SyntaxKind, TextRange, TextSize};
use serde_json::{Value, json};

use analysis::{Analysis, Member, Target};
use lines::{Encoding, LineIndex};

/// The token types of semantic highlighting, in the legend's order.
pub(crate) mod semantic {
    pub const TYPES: &[&str] = &[
        "namespace",
        "type",
        "class",
        "enum",
        "interface",
        "struct",
        "typeParameter",
        "parameter",
        "variable",
        "property",
        "enumMember",
        "function",
        "method",
        "keyword",
        "comment",
        "string",
        "number",
        "operator",
    ];
    pub const TYPE: u32 = 1;
    pub const CLASS: u32 = 2;
    pub const ENUM: u32 = 3;
    pub const INTERFACE: u32 = 4;
    pub const STRUCT: u32 = 5;
    pub const PARAMETER: u32 = 7;
    pub const VARIABLE: u32 = 8;
    pub const PROPERTY: u32 = 9;
    pub const ENUM_MEMBER: u32 = 10;
    pub const FUNCTION: u32 = 11;
    pub const METHOD: u32 = 12;
    pub const KEYWORD: u32 = 13;
    pub const COMMENT: u32 = 14;
    pub const STRING: u32 = 15;
    pub const NUMBER: u32 = 16;
    pub const MODIFIERS: &[&str] = &["declaration", "readonly"];
    pub const DECLARATION: u32 = 1;
    pub const READONLY: u32 = 2;
}

/// The part of a type's name after its package: `Date` of `time.Date`.
pub fn short_type_name(name: &str) -> &str {
    analysis::short(name)
}

/// JSON-RPC error codes.
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const INVALID_REQUEST: i64 = -32600;
const REQUEST_FAILED: i64 = -32803;

/// The file where the library's source `display` is shown, `<prelude>` or
/// `<std>/time/date.dovy`, whose text is `text`: written when it is not
/// there yet.
fn library_file(display: &str, text: &str) -> Option<PathBuf> {
    let dir = std::env::temp_dir().join("dovy-lsp-sources").join(env!("CARGO_PKG_VERSION"));
    let rel = display.strip_prefix("<std>/").map(|r| format!("src/std/{r}")).unwrap_or_else(|| "prelude.dovy".into());
    let path = dir.join(rel);
    if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(&path, text).ok()?;
    }
    Some(path)
}

/// `dovy lsp --source NAME`: the file where a source of the library is
/// shown, named as in a stack trace. The editors open the rows of a
/// recording with it.
pub fn source(name: &str) -> Result<PathBuf, String> {
    let text = match name.strip_prefix("<std>/") {
        Some(path) => crate::stdlib::source(path),
        None => (name == "<prelude>").then_some(dovy_hir::PRELUDE),
    };
    let text = text.ok_or_else(|| format!("the library has no source `{name}`"))?;
    library_file(name, text).ok_or_else(|| format!("cannot write the source `{name}`"))
}

/// Serve the protocol on standard input and output until the editor says
/// `exit`. Whether it said `shutdown` first.
///
/// A program that takes long to check is checked on a thread of its own:
/// what the editor asks meanwhile waits for it, except what can be answered
/// without, which is the completion of what is typed.
pub fn run() -> Result<bool, String> {
    let (tx, rx) = std::sync::mpsc::channel::<Event>();
    let input = tx.clone();
    std::thread::spawn(move || {
        let mut from = BufReader::new(std::io::stdin().lock());
        while let Ok(Some(body)) = crate::dap::read_message(&mut from) {
            let message = serde_json::from_slice(&body).unwrap_or(Value::Null);
            if input.send(Event::Message(message)).is_err() {
                return;
            }
        }
        let _ = input.send(Event::End);
    });
    let mut server = Server::new(Box::new(std::io::stdout()));
    server.wake = Some(tx);
    loop {
        // Typing goes on, most likely: a long check waits for a pause.
        let first = if server.is_due() { rx.recv_timeout(PAUSE) } else { rx.recv().map_err(RecvTimeoutError::from) };
        let first = match first {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => {
                server.go_on();
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(server.shut_down),
        };
        let mut batch = vec![first];
        batch.extend(rx.try_iter());
        for event in batch {
            match event {
                Event::Message(message) => {
                    if let Some(clean) = server.take(message) {
                        return Ok(clean);
                    }
                }
                // The editor closed the stream without `exit`.
                Event::End => return Ok(server.shut_down),
                Event::Checked => {}
            }
        }
        if !server.is_due() {
            server.go_on();
        }
    }
}

/// What the server waits for.
enum Event {
    Message(Value),
    /// A check on another thread ended.
    Checked,
    /// The editor closed the stream.
    End,
}

/// A check that took longer than this is made on another thread.
const SLOW: std::time::Duration = std::time::Duration::from_millis(150);

/// How long the typing stops before such a check starts.
const PAUSE: std::time::Duration = std::time::Duration::from_millis(200);

/// What an editor is told of a request it took back, and of one whose
/// document changed before it was answered: it asks again.
const CANCELLED: i64 = -32800;
const MODIFIED: i64 = -32801;

/// What a check reads, apart from the server.
struct Job {
    session: dovy_hir::incremental::Session,
    texts: Vec<String>,
    migrations: Vec<(String, String)>,
    files: Vec<JobFile>,
    deps: Vec<String>,
    single: bool,
}

struct JobFile {
    path: Option<PathBuf>,
    display: String,
    user: bool,
    script: bool,
}

/// What a check found.
struct Checked {
    session: dovy_hir::incremental::Session,
    analysis: Analysis,
    problems: Vec<actions::Problem>,
    meta: Option<crate::config::Meta>,
    took: std::time::Duration,
}

/// An open document.
struct Doc {
    text: String,
    version: i64,
}

/// A project, or a single file outside any, and its incremental session.
struct Project {
    /// The project's directory, or the single file.
    key: PathBuf,
    single: bool,
    unit: crate::project::Unit,
    /// The canonical path of each of the unit's files on disk.
    paths: Vec<Option<PathBuf>>,
    /// The standard-library modules the files imported when loaded.
    imports: Vec<String>,
    session: dovy_hir::incremental::Session,
    analysis: Option<Analysis>,
    /// The analysis's problems: the checker's and the lints.
    problems: Vec<actions::Problem>,
    /// The useless tests that can go, by their file and those asked for.
    tried: HashMap<(usize, Vec<usize>, bool), trial::Removable>,
    /// The longest check of the program so far.
    took: std::time::Duration,
    dirty: bool,
    /// The documents given diagnostics last time.
    published: HashSet<String>,
    /// The settings of the program's configuration types (24.3).
    meta: crate::config::Meta,
    /// The configuration files to check again.
    config_dirty: bool,
}

pub struct Server {
    out: Box<dyn Write + Send>,
    enc: Encoding,
    docs: HashMap<PathBuf, Doc>,
    /// The URI each document was opened under.
    uris: HashMap<PathBuf, String>,
    projects: Vec<Project>,
    /// Open documents no project holds (outside `src/`, or whose project
    /// does not load): checked for syntax only.
    loose: HashMap<PathBuf, Option<String>>,
    loose_dirty: HashSet<PathBuf>,
    shut_down: bool,
    initialized: bool,
    /// The editor watches files for the server.
    watch: bool,
    /// The editor fills in the arguments of what it completes.
    snippets: bool,
    /// Where a check on another thread says that it ended; none for a
    /// server that checks on its own thread only.
    wake: Option<Sender<Event>>,
    /// The project checked on another thread, and where its result comes.
    checking: Option<(usize, Receiver<Checked>)>,
    /// The requests that wait for a check.
    waiting: Vec<Value>,
}

impl Server {
    pub fn new(out: Box<dyn Write + Send>) -> Server {
        Server {
            out,
            enc: Encoding::Utf16,
            docs: HashMap::new(),
            uris: HashMap::new(),
            projects: Vec::new(),
            loose: HashMap::new(),
            loose_dirty: HashSet::new(),
            shut_down: false,
            initialized: false,
            watch: false,
            snippets: false,
            wake: None,
            checking: None,
            waiting: Vec::new(),
        }
    }

    fn send(&mut self, message: Value) {
        let body = serde_json::to_vec(&message).unwrap();
        let _ = self.out.write_all(&crate::dap::frame(&body)).and_then(|()| self.out.flush());
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    fn log(&mut self, message: &str) {
        self.notify("window/logMessage", json!({ "type": 3, "message": message }));
    }

    /// Handle one message, or keep it for when the program is checked.
    fn take(&mut self, message: Value) -> Option<bool> {
        let method = message["method"].as_str().unwrap_or("");
        let params = &message["params"];
        if method == "$/cancelRequest" {
            let of = |m: &Value| m["id"] == params["id"];
            if let Some(i) = self.waiting.iter().position(of) {
                self.waiting.remove(i);
                self.refuse(&params["id"], CANCELLED, "the request was cancelled");
            }
            return None;
        }
        if method == "textDocument/didChange" {
            // Its positions are those of the text before.
            let doc = &params["textDocument"]["uri"];
            let of = |m: &Value| m["params"]["textDocument"]["uri"] == *doc;
            let (old, kept): (Vec<Value>, Vec<Value>) = std::mem::take(&mut self.waiting).into_iter().partition(of);
            self.waiting = kept;
            for m in old {
                self.refuse(&m["id"], MODIFIED, "the document changed");
            }
        }
        if message.get("id").is_none() || !self.initialized || self.shut_down || !self.behind() {
            return self.handle(message);
        }
        let now = match method {
            "initialize" | "shutdown" | "textDocument/documentSymbol" => true,
            "textDocument/formatting" | "textDocument/rangeFormatting" => true,
            "textDocument/foldingRange" | "textDocument/selectionRange" => true,
            "textDocument/completion" => match self.completion_meanwhile(params) {
                Some(result) => {
                    self.send(json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }));
                    return None;
                }
                None => false,
            },
            _ => false,
        };
        if now {
            return self.handle(message);
        }
        self.waiting.push(message);
        None
    }

    fn refuse(&mut self, id: &Value, code: i64, message: &str) {
        self.send(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }));
    }

    /// Whether a program that takes long to check is behind what the editor
    /// has.
    fn behind(&self) -> bool {
        self.wake.is_some() && (self.checking.is_some() || self.projects.iter().any(|p| p.dirty && p.took > SLOW))
    }

    /// Whether a long check is to start.
    fn is_due(&self) -> bool {
        self.checking.is_none() && self.behind()
    }

    /// Once the messages that came are handled: check what changed, answer
    /// what waited for it.
    fn go_on(&mut self) {
        if let Some((i, result)) = &self.checking {
            let i = *i;
            match result.try_recv() {
                Ok(checked) => {
                    self.checking = None;
                    self.install(i, checked);
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => panic!("the check of the program stopped"),
            }
        }
        if let Some(wake) = self.wake.clone()
            && let Some(i) = self.projects.iter().position(|p| p.dirty && p.took > SLOW)
        {
            let job = self.job(i);
            let (tx, rx) = std::sync::mpsc::channel();
            let worker = std::thread::Builder::new().name("dovy-check".into()).stack_size(crate::COMPILER_STACK);
            let run = move || {
                // A check that stops half way drops `tx`, which says so.
                let _ = tx.send(job.run());
                let _ = wake.send(Event::Checked);
            };
            if worker.spawn(run).is_ok() {
                self.projects[i].dirty = false;
                self.checking = Some((i, rx));
                return;
            }
        }
        self.refresh();
        for message in std::mem::take(&mut self.waiting) {
            self.handle(message);
        }
    }

    /// Wait for the check on the other thread, if there is one.
    fn settle(&mut self) {
        if let Some((i, result)) = self.checking.take() {
            let checked = result.recv().expect("the check of the program ends");
            self.install(i, checked);
        }
    }

    /// Handle one message; `Some` when the server is to stop, with whether
    /// it was shut down first.
    pub fn handle(&mut self, message: Value) -> Option<bool> {
        let method = message["method"].as_str().unwrap_or("").to_string();
        let id = message.get("id").cloned();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let Some(id) = id else {
            // A notification.
            if method == "exit" {
                return Some(self.shut_down);
            }
            self.notification(&method, &params);
            return None;
        };
        if method.is_empty() {
            // A response to a request of ours; we send none that need one.
            return None;
        }
        let reply = if !self.initialized && method != "initialize" {
            Err((-32002, "the server is not initialized".to_string()))
        } else if self.shut_down {
            Err((INVALID_REQUEST, "the server is shut down".to_string()))
        } else {
            self.request(&method, &params)
        };
        let message = match reply {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, msg)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg } }),
        };
        self.send(message);
        None
    }

    fn notification(&mut self, method: &str, params: &Value) {
        match method {
            "textDocument/didOpen" => {
                let doc = &params["textDocument"];
                let Some(uri) = doc["uri"].as_str() else { return };
                let Some(path) = uri_to_path(uri) else { return };
                let key = canonical(&path);
                let text = doc["text"].as_str().unwrap_or("").to_string();
                let version = doc["version"].as_i64().unwrap_or(0);
                self.docs.insert(key.clone(), Doc { text, version });
                self.uris.insert(key.clone(), uri.to_string());
                self.attach(&key);
            }
            "textDocument/didChange" => {
                let Some(key) = doc_key(params) else { return };
                let Some(doc) = self.docs.get_mut(&key) else { return };
                for change in params["contentChanges"].as_array().into_iter().flatten() {
                    let text = change["text"].as_str().unwrap_or("");
                    match change.get("range") {
                        Some(range) if !range.is_null() => {
                            let ix = LineIndex::new(&doc.text);
                            let (start, end) = (
                                offset_of(&ix, &doc.text, &range["start"], self.enc),
                                offset_of(&ix, &doc.text, &range["end"], self.enc),
                            );
                            let (start, end) = (start.min(end), end.max(start));
                            doc.text.replace_range(start..end, text);
                        }
                        _ => doc.text = text.to_string(),
                    }
                }
                doc.version = params["textDocument"]["version"].as_i64().unwrap_or(doc.version);
                self.touch(&key);
            }
            "textDocument/didSave" => {
                let Some(key) = doc_key(params) else { return };
                // What is saved is what the unit reads from disk.
                if let Some(text) = self.docs.get(&key).map(|d| d.text.clone()) {
                    for p in &mut self.projects {
                        if let Some(i) = p.paths.iter().position(|x| x.as_ref() == Some(&key)) {
                            p.unit.files[i].text = text.clone();
                        }
                    }
                }
            }
            "textDocument/didClose" => {
                let Some(key) = doc_key(params) else { return };
                self.docs.remove(&key);
                if self.loose.remove(&key).is_some()
                    && let Some(uri) = self.uris.get(&key).cloned()
                {
                    self.notify("textDocument/publishDiagnostics", json!({ "uri": uri, "diagnostics": [] }));
                }
                // The project reads the file from disk again.
                let disk = std::fs::read_to_string(&key).ok();
                for p in &mut self.projects {
                    if let Some(i) = p.paths.iter().position(|x| x.as_ref() == Some(&key)) {
                        if let Some(text) = &disk {
                            p.unit.files[i].text = text.clone();
                        }
                        p.dirty = true;
                    }
                }
            }
            "initialized" => {
                // Hear of `.dovy` files and manifests that come, go or
                // change on disk, when the editor can say so.
                if self.watch {
                    let watchers = json!([
                        { "globPattern": "**/*.dovy" },
                        { "globPattern": "**/dovy.toml" },
                        { "globPattern": "**/config/*.{toml,yaml,yml,json,properties}" },
                    ]);
                    let registration = json!({
                        "id": "dovy-files",
                        "method": "workspace/didChangeWatchedFiles",
                        "registerOptions": { "watchers": watchers },
                    });
                    self.send(json!({
                        "jsonrpc": "2.0",
                        "id": "register-watchers",
                        "method": "client/registerCapability",
                        "params": { "registrations": [registration] },
                    }));
                }
            }
            "workspace/didChangeWatchedFiles" => {
                let mut reload: Vec<PathBuf> = Vec::new();
                for change in params["changes"].as_array().into_iter().flatten() {
                    let Some(path) = change["uri"].as_str().and_then(uri_to_path) else { continue };
                    let key = canonical(&path);
                    if crate::config::is_config_file(&key) {
                        for p in &mut self.projects {
                            if key.starts_with(&p.key) {
                                p.config_dirty = true;
                            }
                        }
                        continue;
                    }
                    let created_or_deleted = change["type"] != 2;
                    let manifest = path.file_name().is_some_and(|n| n == "dovy.toml");
                    for p in &mut self.projects {
                        let inside = !p.single && path.starts_with(&p.key) || key.starts_with(&p.key);
                        if !inside && p.key != key {
                            continue;
                        }
                        if manifest || created_or_deleted {
                            if !reload.contains(&p.key) {
                                reload.push(p.key.clone());
                            }
                        } else if let Some(i) = p.paths.iter().position(|x| x.as_ref() == Some(&key))
                            && !self.docs.contains_key(&key)
                            && let Ok(text) = std::fs::read_to_string(&key)
                        {
                            // Saved by another program: read it again.
                            p.unit.files[i].text = text;
                            p.dirty = true;
                        }
                    }
                }
                for key in reload {
                    self.reload(&key);
                }
                // Open documents the projects now hold are no longer loose.
                let held: Vec<PathBuf> = self
                    .loose
                    .keys()
                    .filter(|k| self.projects.iter().any(|p| p.paths.iter().any(|x| x.as_ref() == Some(*k))))
                    .cloned()
                    .collect();
                for k in held {
                    self.loose.remove(&k);
                }
            }
            _ => {}
        }
    }

    fn request(&mut self, method: &str, params: &Value) -> Result<Value, (i64, String)> {
        if matches!(
            method,
            "textDocument/completion"
                | "textDocument/hover"
                | "textDocument/definition"
                | "textDocument/references"
                | "textDocument/prepareRename"
                | "textDocument/rename"
                | "textDocument/codeAction"
        ) && doc_key(params).is_some_and(|k| crate::config::is_config_file(&k))
        {
            return Ok(self.config_request(method, params).unwrap_or(Value::Null));
        }
        match method {
            "initialize" => {
                self.initialized = true;
                self.watch = params["capabilities"]["workspace"]["didChangeWatchedFiles"]["dynamicRegistration"]
                    .as_bool()
                    .unwrap_or(false);
                let offered = &params["capabilities"]["general"]["positionEncodings"];
                let utf8 = offered.as_array().is_some_and(|a| a.iter().any(|e| e == "utf-8"));
                self.enc = if utf8 { Encoding::Utf8 } else { Encoding::Utf16 };
                self.snippets =
                    params["capabilities"]["textDocument"]["completion"]["completionItem"]["snippetSupport"]
                        .as_bool()
                        .unwrap_or(false);
                Ok(json!({
                    "capabilities": {
                        "positionEncoding": if utf8 { "utf-8" } else { "utf-16" },
                        "textDocumentSync": { "openClose": true, "change": 2, "save": { "includeText": false } },
                        "hoverProvider": true,
                        "definitionProvider": true,
                        "typeDefinitionProvider": true,
                        "implementationProvider": true,
                        "inlayHintProvider": true,
                        "callHierarchyProvider": true,
                        "typeHierarchyProvider": true,
                        "codeActionProvider": {
                            "codeActionKinds": ["quickfix", "refactor.extract", "refactor.inline", "refactor.rewrite", "source.fixAll.dovy", "source.organizeImports"],
                        },
                        "referencesProvider": true,
                        "documentHighlightProvider": true,
                        "documentSymbolProvider": true,
                        "workspaceSymbolProvider": true,
                        "renameProvider": { "prepareProvider": true },
                        "documentFormattingProvider": true,
                        "documentRangeFormattingProvider": true,
                        "completionProvider": { "triggerCharacters": [".", "@"] },
                        "foldingRangeProvider": true,
                        "selectionRangeProvider": true,
                        "signatureHelpProvider": { "triggerCharacters": ["(", ","], "retriggerCharacters": [","] },
                        "semanticTokensProvider": {
                            "legend": { "tokenTypes": semantic::TYPES, "tokenModifiers": semantic::MODIFIERS },
                            "full": true,
                        },
                    },
                    "serverInfo": { "name": "dovy", "version": env!("CARGO_PKG_VERSION") },
                }))
            }
            "shutdown" => {
                self.shut_down = true;
                Ok(Value::Null)
            }
            "textDocument/hover" => match self.original_hover(params) {
                Some(h) => Ok(h),
                None => self.hover(params),
            },
            "dovy/generatedCode" => self.generated_code(params),
            "dovy/originalSource" => Ok(self.original_source(params)),
            "textDocument/definition" => match self.original_location(params) {
                Some(l) => Ok(l),
                None => self.definition(params, false),
            },
            "textDocument/typeDefinition" => self.definition(params, true),
            "textDocument/references" => self.references(params),
            "textDocument/implementation" => self.implementation(params),
            "textDocument/inlayHint" => self.inlay_hints(params),
            "textDocument/codeAction" => self.code_actions(params),
            "textDocument/prepareCallHierarchy" => self.prepare_hierarchy(params, false),
            "textDocument/prepareTypeHierarchy" => self.prepare_hierarchy(params, true),
            "callHierarchy/incomingCalls" => self.calls(params, true),
            "callHierarchy/outgoingCalls" => self.calls(params, false),
            "typeHierarchy/supertypes" => self.types(params, true),
            "typeHierarchy/subtypes" => self.types(params, false),
            "textDocument/documentHighlight" => self.highlights(params),
            "textDocument/documentSymbol" => self.document_symbols(params),
            "workspace/symbol" => self.workspace_symbols(params),
            "textDocument/prepareRename" => self.prepare_rename(params),
            "textDocument/rename" => self.rename(params),
            "textDocument/formatting" | "textDocument/rangeFormatting" => self.format(params),
            "textDocument/completion" => self.completion(params),
            "textDocument/foldingRange" => Ok(self.folding_ranges(params)),
            "textDocument/selectionRange" => Ok(self.selection_ranges(params)),
            "textDocument/signatureHelp" => self.signature_help(params),
            "textDocument/semanticTokens/full" => self.semantic_tokens(params),
            _ => Err((METHOD_NOT_FOUND, format!("`{method}` is not supported"))),
        }
    }

    // ------------------------------------------------------------ projects

    /// Find or load the project of an opened document.
    fn attach(&mut self, key: &Path) {
        // A configuration file: checked against its project's types.
        if crate::config::is_config_file(key)
            && let Some(root) = key.parent().and_then(|d| d.parent()).and_then(|d| crate::project::find_root(d).ok())
        {
            let root = canonical(&root);
            if let Some(p) = self.projects.iter_mut().find(|p| p.key == root) {
                p.config_dirty = true;
                return;
            }
            if let Ok(p) = load(&root, false) {
                self.projects.push(p);
                return;
            }
        }
        if let Some(p) = self.projects.iter_mut().find(|p| p.paths.iter().any(|x| x.as_deref() == Some(key))) {
            p.dirty = true;
            return;
        }
        let root = key.parent().and_then(|d| crate::project::find_root(d).ok()).map(|r| canonical(&r));
        let project_key = root.clone().unwrap_or_else(|| key.to_path_buf());
        // A file new to a loaded project: load the project again.
        if self.projects.iter().any(|p| p.key == project_key) {
            self.reload(&project_key);
        } else {
            match load(&project_key, root.is_none()) {
                Ok(p) => self.projects.push(p),
                Err(e) => {
                    self.loose.insert(key.to_path_buf(), Some(e));
                    self.loose_dirty.insert(key.to_path_buf());
                    return;
                }
            }
        }
        if !self.projects.iter().any(|p| p.paths.iter().any(|x| x.as_deref() == Some(key))) {
            self.loose.insert(key.to_path_buf(), None);
            self.loose_dirty.insert(key.to_path_buf());
        }
    }

    fn reload(&mut self, project_key: &Path) {
        self.settle();
        let Some(i) = self.projects.iter().position(|p| p.key == project_key) else { return };
        let single = self.projects[i].single;
        match load(project_key, single) {
            Ok(mut fresh) => {
                let old = &mut self.projects[i];
                fresh.session = std::mem::take(&mut old.session);
                fresh.published = std::mem::take(&mut old.published);
                *old = fresh;
            }
            Err(e) => self.log(&format!("dovy: cannot load {}: {e}", project_key.display())),
        }
    }

    /// A document changed.
    fn touch(&mut self, key: &Path) {
        if crate::config::is_config_file(key) {
            for p in &mut self.projects {
                if key.starts_with(&p.key) {
                    p.config_dirty = true;
                }
            }
        }
        for p in &mut self.projects {
            if p.paths.iter().any(|x| x.as_deref() == Some(key)) {
                p.dirty = true;
            }
        }
        if self.loose.contains_key(key) {
            self.loose_dirty.insert(key.to_path_buf());
        }
    }

    /// Check the projects whose files changed, and publish what changed in
    /// the diagnostics.
    pub fn refresh(&mut self) {
        self.settle();
        for i in 0..self.projects.len() {
            if self.projects[i].dirty || self.projects[i].analysis.is_none() {
                self.check(i);
            }
            if self.projects[i].config_dirty {
                self.check_configs(i);
            }
        }
        let loose: Vec<PathBuf> = self.loose_dirty.drain().collect();
        for key in loose {
            let Some(error) = self.loose.get(&key).cloned() else { continue };
            let (Some(doc), Some(uri)) = (self.docs.get(&key), self.uris.get(&key).cloned()) else { continue };
            let ix = LineIndex::new(&doc.text);
            let mut diags: Vec<Value> = dovy_syntax::parse(&doc.text)
                .errors()
                .iter()
                .map(|e| diagnostic(&ix, &doc.text, e.range, &e.message, None, 1, self.enc))
                .collect();
            if let Some(e) = error {
                diags.insert(0, diagnostic(&ix, &doc.text, TextRange::empty(0.into()), &e, None, 2, self.enc));
            }
            self.notify("textDocument/publishDiagnostics", json!({ "uri": uri, "diagnostics": diags }));
        }
    }

    /// The texts of project `i`'s files, with the editor's in place of
    /// the saved ones.
    fn texts(&self, i: usize) -> Vec<String> {
        let p = &self.projects[i];
        p.unit
            .files
            .iter()
            .zip(&p.paths)
            .map(|(f, path)| match path.as_ref().and_then(|k| self.docs.get(k)) {
                Some(doc) => doc.text.clone(),
                None => f.text.clone(),
            })
            .collect()
    }

    fn check(&mut self, i: usize) {
        let checked = self.job(i).run();
        self.projects[i].dirty = false;
        self.install(i, checked);
    }

    /// What is needed to check project `i`, its session taken with it.
    fn job(&mut self, i: usize) -> Job {
        let mut texts = self.texts(i);
        // A new import may bring standard-library packages in.
        let imports = imported(&self.projects[i].unit, &texts);
        if imports != self.projects[i].imports {
            restd(&mut self.projects[i], &texts);
            self.projects[i].imports = imports;
            texts = self.texts(i);
        }
        let p = &mut self.projects[i];
        p.tried.clear();
        let packages: Vec<&str> = p.unit.files.iter().map(|f| f.package.as_str()).collect();
        let scripts: Vec<bool> = p.unit.files.iter().map(|f| f.script).collect();
        p.session.set_packages(&packages);
        p.session.set_projects(&p.unit.file_scope, &p.unit.scopes);
        p.session.set_scripts(&scripts);
        // A project is checked as `dovy test` sees it: test blocks and the
        // files under `tests/` are checked too.
        let view = p.unit.root.as_ref().filter(|_| !p.single).map(|root| {
            let tests = root.join("tests");
            let test_files = p
                .unit
                .files
                .iter()
                .map(|f| {
                    f.path.file_stem().is_some_and(|s| s.to_string_lossy().ends_with("_test"))
                        || f.path.starts_with(&tests)
                })
                .collect();
            dovy_hir::testing::TestView { test_files, runner: None }
        });
        p.session.set_tests(view);
        p.session.library = p.unit.library || p.unit.package_only;
        dovy_hir::embed::set_embeds(crate::project::embeds_in(&p.unit, texts.iter().map(String::as_str)));
        let file = |(f, path): (&crate::project::File, &Option<PathBuf>)| JobFile {
            path: path.clone(),
            display: f.display.clone(),
            user: !f.generated,
            script: f.script,
        };
        let deps = p.unit.scopes.first().map_or(&[][..], |s| &s.deps);
        Job {
            session: std::mem::take(&mut p.session),
            texts,
            migrations: p.unit.migrations.clone(),
            files: p.unit.files.iter().zip(&p.paths).map(file).collect(),
            deps: deps.iter().filter(|(_, v)| !v.starts_with("std.")).map(|(k, _)| k.clone()).collect(),
            single: p.single,
        }
    }

    /// Take the result of a check of project `i`, and publish what changed
    /// in the diagnostics.
    fn install(&mut self, i: usize, checked: Checked) {
        let Checked { session, analysis, problems, meta, took } = checked;
        let p = &mut self.projects[i];
        p.session = session;
        p.took = p.took.max(took);
        if let Some(meta) = meta {
            // A program with errors keeps the settings it had.
            if !meta.is_empty() || analysis.diags.is_empty() {
                p.meta = meta;
            }
            p.config_dirty = true;
        }
        // Another check follows: the places are those of an older text.
        if p.dirty {
            p.analysis = Some(analysis);
            p.problems = problems;
            return;
        }

        // Diagnostics, by document: every file of the program, open or not.
        let mut by_file: Vec<Vec<Value>> = vec![Vec::new(); analysis.files.len()];
        for pr in &problems {
            let f = &analysis.files[pr.file];
            if f.path.is_some() {
                by_file[pr.file].push(problem_json(f, pr, self.enc));
            }
        }
        let mut now = HashSet::new();
        let mut messages = Vec::new();
        for (k, diags) in by_file.into_iter().enumerate() {
            let Some(path) = &analysis.files[k].path else { continue };
            let uri = self.uris.get(path).cloned().unwrap_or_else(|| path_to_uri(path));
            // Open documents hear after every check, the others when what
            // they had changes.
            if diags.is_empty() && !p.published.contains(&uri) && !self.docs.contains_key(path) {
                continue;
            }
            if !diags.is_empty() {
                now.insert(uri.clone());
            }
            let version = self.docs.get(path).map(|d| d.version);
            messages.push(json!({ "uri": uri, "version": version, "diagnostics": diags }));
        }
        p.published = now;
        p.analysis = Some(analysis);
        p.problems = problems;
        for m in messages {
            self.notify("textDocument/publishDiagnostics", m);
        }
    }

    /// Check the configuration files of project `i` and publish their
    /// problems: the open ones as the editor has them, the others as saved.
    /// The configuration files of a project in read order, with the
    /// editor's text of those that are open.
    fn config_texts(&self, i: usize) -> Vec<(PathBuf, String)> {
        let p = &self.projects[i];
        if p.single {
            return Vec::new();
        }
        let mut paths: Vec<PathBuf> = crate::config::project_files(&p.key).iter().map(|x| canonical(x)).collect();
        for k in self.docs.keys() {
            if crate::config::is_config_file(k) && k.starts_with(&p.key) && !paths.contains(k) {
                paths.push(k.clone());
            }
        }
        let mut texts: Vec<(PathBuf, String)> = paths
            .iter()
            .filter_map(|k| match self.docs.get(k) {
                Some(d) => Some((k.clone(), d.text.clone())),
                None => std::fs::read_to_string(k).ok().map(|t| (k.clone(), t)),
            })
            .collect();
        crate::config::read_order(&mut texts);
        texts
    }

    /// A range in a configuration file's text, for the editor.
    fn text_range(&self, text: &str, r: TextRange) -> Value {
        let ix = LineIndex::new(text);
        let (sl, sc) = ix.position(text, r.start().into(), self.enc);
        let (el, ec) = ix.position(text, r.end().into(), self.enc);
        json!({ "start": { "line": sl, "character": sc }, "end": { "line": el, "character": ec } })
    }

    fn path_uri(&self, path: &Path) -> String {
        self.uris.get(path).cloned().unwrap_or_else(|| path_to_uri(path))
    }

    /// Every place in the configuration files that sets a key a field is
    /// read under.
    fn field_key_uses(&self, pi: usize, adt: dovy_hir::AdtId, index: usize) -> Vec<Value> {
        let files = self.config_texts(pi);
        let mut out = Vec::new();
        for (path, _) in self.projects[pi].meta.keys_of_field(adt, index) {
            for (file, text, r) in crate::config::key_uses(&files, &path) {
                out.push(json!({ "uri": self.path_uri(&file), "range": self.text_range(&text, r) }));
            }
        }
        out
    }

    /// The edits that rename a field to `new`: in the program and, where
    /// its key follows its name, in every configuration file.
    fn field_rename(&self, pi: usize, target: Target, new: &str) -> HashMap<String, Vec<Value>> {
        let a = self.analysis(pi);
        let mut changes: HashMap<String, Vec<Value>> = HashMap::new();
        for o in a.renamed(target) {
            let Some(uri) = self.file_uri(a, o.file) else { continue };
            changes
                .entry(uri)
                .or_default()
                .push(json!({ "range": self.range_json(a, o.file, o.range), "newText": new }));
        }
        if let Target::Field(adt, index) = target {
            let files = self.config_texts(pi);
            for (path, follows) in self.projects[pi].meta.keys_of_field(adt, index) {
                if !follows {
                    continue;
                }
                for (file, text, r, written) in crate::config::rename_edits(&files, &path, new) {
                    changes
                        .entry(self.path_uri(&file))
                        .or_default()
                        .push(json!({ "range": self.text_range(&text, r), "newText": written }));
                }
            }
        }
        changes
    }

    fn check_configs(&mut self, i: usize) {
        self.projects[i].config_dirty = false;
        let p = &self.projects[i];
        if p.single {
            return;
        }
        let texts = self.config_texts(i);
        let all = crate::config::project_problems(&p.meta, &texts);
        let mut messages = Vec::new();
        for ((k, text), problems) in texts.iter().zip(all) {
            let ix = LineIndex::new(text);
            let diags: Vec<Value> = problems
                .iter()
                .map(|pr| {
                    let severity = if pr.severity == crate::config::Severity::Error { 1 } else { 2 };
                    diagnostic(&ix, text, pr.range, &pr.message, pr.help.as_deref(), severity, self.enc)
                })
                .collect();
            let uri = self.uris.get(k).cloned().unwrap_or_else(|| path_to_uri(k));
            if diags.is_empty() && !self.docs.contains_key(k) {
                continue;
            }
            let version = self.docs.get(k).map(|d| d.version);
            messages.push(json!({ "uri": uri, "version": version, "diagnostics": diags }));
        }
        for m in messages {
            self.notify("textDocument/publishDiagnostics", m);
        }
    }

    /// An open configuration file at a request's position: its project,
    /// text, format and byte offset.
    fn config_doc(&mut self, params: &Value) -> Option<(usize, String, crate::config::Format, usize)> {
        let key = doc_key(params)?;
        if !crate::config::is_config_file(&key) {
            return None;
        }
        self.refresh();
        let pi = self.projects.iter().position(|p| !p.single && key.starts_with(&p.key))?;
        let text = self.docs.get(&key).map(|d| d.text.clone()).or_else(|| std::fs::read_to_string(&key).ok())?;
        let format = crate::config::Format::of(&key)?;
        let ix = LineIndex::new(&text);
        let pos = &params["position"];
        let offset = if pos.is_null() { 0 } else { offset_of(&ix, &text, pos, self.enc) };
        Some((pi, text, format, offset))
    }

    fn config_request(&mut self, method: &str, params: &Value) -> Option<Value> {
        let (pi, text, format, offset) = self.config_doc(params)?;
        let meta = &self.projects[pi].meta;
        let ix = LineIndex::new(&text);
        let enc = self.enc;
        let range = |r: TextRange| {
            let (sl, sc) = ix.position(&text, r.start().into(), enc);
            let (el, ec) = ix.position(&text, r.end().into(), enc);
            json!({ "start": { "line": sl, "character": sc }, "end": { "line": el, "character": ec } })
        };
        Some(match method {
            "textDocument/completion" => {
                let items: Vec<Value> = crate::config::complete(meta, &text, offset, format)
                    .into_iter()
                    .map(|i| {
                        let mut v =
                            json!({ "label": i.label, "kind": i.kind, "detail": i.detail, "insertText": i.insert });
                        if let Some(d) = i.doc {
                            v["documentation"] = json!({ "kind": "markdown", "value": d });
                        }
                        v
                    })
                    .collect();
                json!({ "isIncomplete": false, "items": items })
            }
            "textDocument/hover" => {
                match crate::config::hover_in(meta, &self.config_texts(pi), &text, offset, format) {
                    Some((value, r)) => {
                        json!({ "contents": { "kind": "markdown", "value": value }, "range": range(r) })
                    }
                    None => Value::Null,
                }
            }
            "textDocument/definition" => {
                let Some((file, r)) = crate::config::definition(meta, &text, offset, format) else {
                    return Some(Value::Null);
                };
                let a = self.projects[pi].analysis.as_ref()?;
                match self.location(a, file, r) {
                    Some(l) => l,
                    None => Value::Null,
                }
            }
            "textDocument/references" => {
                let Some(path) = crate::config::path_at(meta, &text, offset, format) else { return Some(json!([])) };
                let field = meta.prop(&path).and_then(|p| p.field).or_else(|| meta.group(&path).and_then(|g| g.field));
                let mut out = Vec::new();
                if let Some((adt, index)) = field
                    && let Some(a) = self.projects[pi].analysis.as_ref()
                {
                    let declaration = params["context"]["includeDeclaration"].as_bool().unwrap_or(true);
                    out.extend(
                        a.references(Target::Field(adt, index))
                            .filter(|o| declaration || !o.def)
                            .filter_map(|o| self.location(a, o.file, o.range)),
                    );
                    out.extend(self.field_key_uses(pi, adt, index));
                } else {
                    for (file, t, r) in crate::config::key_uses(&self.config_texts(pi), &path) {
                        out.push(json!({ "uri": self.path_uri(&file), "range": self.text_range(&t, r) }));
                    }
                }
                Value::Array(out)
            }
            "textDocument/prepareRename" => match crate::config::renamable_at(meta, &text, offset, format) {
                Some((r, written, _)) => json!({ "range": range(r), "placeholder": written }),
                None => Value::Null,
            },
            "textDocument/rename" => {
                let (_, written, (adt, index)) = crate::config::renamable_at(meta, &text, offset, format)?;
                let new = params["newName"].as_str().unwrap_or("").trim_matches('"').to_string();
                let field = crate::config::meta::rename_back(&new);
                let valid = field.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
                    && field.chars().all(|c| c.is_alphanumeric() || c == '_')
                    && SyntaxKind::from_keyword(&field).is_none();
                if !valid || written.is_empty() {
                    return Some(Value::Null);
                }
                json!({ "changes": self.field_rename(pi, Target::Field(adt, index), &field) })
            }
            "textDocument/codeAction" => {
                let files = self.config_texts(pi);
                let key = doc_key(params)?;
                let at = files.iter().position(|(k, _)| *k == key)?;
                let all = crate::config::project_problems(meta, &files);
                let r = &params["range"];
                let start = offset_of(&ix, &text, &r["start"], enc);
                let end = offset_of(&ix, &text, &r["end"], enc).max(start);
                let want = TextRange::new(TextSize::from(start as u32), TextSize::from(end as u32));
                let uri = self.path_uri(&key);
                let actions: Vec<Value> = crate::config::fixes_in(&all[at], want)
                    .into_iter()
                    .map(|(p, f)| {
                        let severity = if p.severity == crate::config::Severity::Error { 1 } else { 2 };
                        json!({
                            "title": f.title,
                            "kind": "quickfix",
                            "isPreferred": true,
                            "diagnostics": [diagnostic(&ix, &text, p.range, &p.message, p.help.as_deref(), severity, enc)],
                            "edit": { "changes": { uri.clone(): [{ "range": range(f.range), "newText": f.text }] } },
                        })
                    })
                    .collect();
                Value::Array(actions)
            }
            _ => Value::Null,
        })
    }

    // ------------------------------------------------------------ requests

    /// The analysis, file and byte offset a request's position names.
    fn locate(&mut self, params: &Value) -> Result<(usize, usize, usize), (i64, String)> {
        let key = doc_key(params).ok_or((INVALID_PARAMS, "no document".to_string()))?;
        self.refresh();
        let (pi, fi) = self
            .projects
            .iter()
            .enumerate()
            .find_map(|(i, p)| p.paths.iter().position(|x| x.as_ref() == Some(&key)).map(|f| (i, f)))
            .ok_or((REQUEST_FAILED, "this document is not part of a project that loads".to_string()))?;
        let a = self.projects[pi].analysis.as_ref().ok_or((REQUEST_FAILED, "not checked".to_string()))?;
        let f = &a.files[fi];
        let pos = &params["position"];
        let offset = if pos.is_null() { 0 } else { offset_of(&f.lines, &f.text, pos, self.enc) };
        Ok((pi, fi, offset))
    }

    fn analysis(&self, pi: usize) -> &Analysis {
        self.projects[pi].analysis.as_ref().unwrap()
    }

    fn range_json(&self, a: &Analysis, file: usize, range: TextRange) -> Value {
        let f = &a.files[file];
        let (sl, sc) = f.lines.position(&f.text, range.start().into(), self.enc);
        let (el, ec) = f.lines.position(&f.text, range.end().into(), self.enc);
        json!({ "start": { "line": sl, "character": sc }, "end": { "line": el, "character": ec } })
    }

    fn location(&self, a: &Analysis, file: usize, range: TextRange) -> Option<Value> {
        let uri = self.file_uri(a, file)?;
        Some(json!({ "uri": uri, "range": self.range_json(a, file, range) }))
    }

    /// The URI of a file of the analysis. The standard library and the
    /// prelude are written out once, read-only, so the editor can show them.
    fn file_uri(&self, a: &Analysis, file: usize) -> Option<String> {
        let f = &a.files[file];
        if let Some(path) = &f.path {
            return Some(self.uris.get(path).cloned().unwrap_or_else(|| path_to_uri(path)));
        }
        Some(path_to_uri(&library_file(&f.display, &f.text)?))
    }

    fn hover(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let (pi, fi, offset) = self.locate(params)?;
        let a = self.analysis(pi);
        // On an annotation of a type: what the compiler wrote for it.
        if let Some((adt, Some(range), code)) = a.generated_at(fi, offset)
            && !code.is_empty()
        {
            let mut value = format!(
                "Generated for `{}`:\n\n```dovy\n{}\n```",
                analysis::short(&a.hir.adt(adt).name),
                code.iter().map(|c| c.trim_end()).collect::<Vec<_>>().join("\n\n")
            );
            if let Some(t @ Target::Annotation(_)) = a.occ_at(fi, offset).map(|o| o.target) {
                value.push_str(&format!("\n\n```dovy\n{}\n```", a.describe(t)));
                if let Some(d) = a.def_of(t).and_then(|(f, r)| a.docs(f, r)) {
                    value.push_str(&format!("\n\n{d}"));
                }
                if let Some(s) = a.stands_for(t) {
                    value.push_str(&format!("\n\n{s}"));
                }
            }
            return Ok(
                json!({ "contents": { "kind": "markdown", "value": value }, "range": self.range_json(a, fi, range) }),
            );
        }
        let (code, range, docs) = match a.occ_at(fi, offset) {
            Some(o) => {
                let docs = a.def_of(o.target).and_then(|(f, r)| a.docs(f, r));
                let docs = [docs, a.stands_for(o.target)].into_iter().flatten().collect::<Vec<_>>().join("\n\n");
                (proofs::described(a, o.target), o.range, Some(docs).filter(|d| !d.is_empty()))
            }
            None => match proofs::clause_at(a, fi, offset) {
                Some((range, clause, met)) => (clause, range, Some(met)),
                None => match a.expr_at(fi, offset) {
                    Some((range, ty)) => (a.hir.show(ty), range, None),
                    None => return Ok(Value::Null),
                },
            },
        };
        let mut value = format!("```dovy\n{code}\n```");
        let known = a.known_at(fi, range);
        if !known.is_empty() {
            value.push_str(&format!("\n\nKnown here: {}", known.join(", ")));
        }
        for c in proofs::at(a, fi, offset) {
            value.push_str(&format!("\n\n{}", proofs::said(a, &c, &known)));
        }
        if let Some(d) = docs {
            value.push_str("\n\n");
            value.push_str(&d);
        }
        if let Some(Target::Func(f)) = a.occ_at(fi, offset).map(|o| o.target) {
            let wraps = a.wrappers(f);
            if !wraps.is_empty() {
                let shown: Vec<String> = wraps.iter().map(|w| format!("- `{w}`")).collect();
                value.push_str(&format!("\n\nWrapped by, outermost first:\n\n{}", shown.join("\n")));
            }
        }
        if let Some(Target::Field(adt, index)) = a.occ_at(fi, offset).map(|o| o.target) {
            let meta = &self.projects[pi].meta;
            let keys = meta.keys_of_field(adt, index);
            if !keys.is_empty() {
                let files = self.config_texts(pi);
                for (path, _) in keys {
                    let shown = meta.prop(&path).map(|p| p.kebab()).unwrap_or_else(|| path.join("."));
                    value.push_str(&format!("\n\n---\nConfiguration key `{shown}`. "));
                    if meta.prop(&path).is_some() {
                        value.push_str(&crate::config::set_in(meta, &files, &path));
                    }
                }
            }
        }
        Ok(json!({ "contents": { "kind": "markdown", "value": value }, "range": self.range_json(a, fi, range) }))
    }

    /// The original of the migrated part around the request's position
    /// (16.8), from the editor's text of the document or the file's.
    fn original_of(&self, params: &Value) -> Option<migrated::Original> {
        let key = doc_key(params)?;
        let line = params["position"]["line"].as_u64()? as usize;
        let text = match self.docs.get(&key) {
            Some(d) => d.text.clone(),
            None => std::fs::read_to_string(&key).ok()?,
        };
        migrated::original_at(&key, &text, line)
    }

    fn original_range(o: &migrated::Original) -> Value {
        json!({ "start": { "line": o.first - 1, "character": 0 }, "end": { "line": o.last, "character": 0 } })
    }

    /// `dovy/originalSource`: the original file and lines of the migrated
    /// part around a position, with their text, or null outside one.
    fn original_source(&self, params: &Value) -> Value {
        match self.original_of(params) {
            Some(o) => json!({
                "uri": path_to_uri(&o.path),
                "range": Self::original_range(&o),
                "language": migrated::language(&o.path),
                "found": o.found,
                "code": migrated::code(&o),
                "marker": o.marker,
            }),
            None => Value::Null,
        }
    }

    /// Hover on a source-map comment: the original's lines.
    fn original_hover(&self, params: &Value) -> Option<Value> {
        let o = self.original_of(params)?;
        let line = params["position"]["line"].as_u64()? as usize;
        if line != o.marker {
            return None;
        }
        let name = o.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let value = match migrated::code(&o) {
            Some(code) => format!(
                "Migrated from `{name}`, lines {}-{}:\n\n```{}\n{code}\n```",
                o.first,
                o.last,
                migrated::language(&o.path)
            ),
            None => format!(
                "Migrated from `{name}`, lines {}-{}; the original is not at `{}`",
                o.first,
                o.last,
                // Without the `\\?\` of Windows' verbatim paths.
                o.path.display().to_string().trim_start_matches(r"\\?\")
            ),
        };
        Some(json!({ "contents": { "kind": "markdown", "value": value } }))
    }

    /// Go to definition on a source-map comment: the original's lines.
    fn original_location(&self, params: &Value) -> Option<Value> {
        let o = self.original_of(params)?;
        let line = params["position"]["line"].as_u64()? as usize;
        (line == o.marker && o.found).then(|| json!({ "uri": path_to_uri(&o.path), "range": Self::original_range(&o) }))
    }

    /// `dovy/generatedCode`: the members and types the compiler wrote for
    /// the type declared around a position, as one Dovy text, or null.
    fn generated_code(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let (pi, fi, offset) = self.locate(params)?;
        let a = self.analysis(pi);
        Ok(match a.generated_at(fi, offset) {
            Some((adt, _, code)) => json!({
                "type": a.hir.adt(adt).name,
                "code": code.iter().map(|c| c.trim_end()).collect::<Vec<_>>().join("\n\n"),
            }),
            None => Value::Null,
        })
    }

    fn definition(&mut self, params: &Value, type_def: bool) -> Result<Value, (i64, String)> {
        let (pi, fi, offset) = self.locate(params)?;
        let a = self.analysis(pi);
        let target = match a.occ_at(fi, offset) {
            Some(o) if !type_def => Some(o.target),
            found => {
                let ty = match found.map(|o| o.target) {
                    Some(Target::Local(f, l)) => a.hir.func(f).body.as_ref().map(|b| b.local(l).ty),
                    Some(Target::Field(adt, i)) => Some(a.hir.adt(adt).fields[i].ty),
                    Some(Target::Func(f)) => Some(a.hir.func(f).ret),
                    Some(t @ (Target::Adt(_) | Target::Trait(_))) => return self.target_location(pi, t),
                    _ => a.expr_at(fi, offset).map(|(_, t)| t),
                };
                ty.and_then(|t| {
                    let t = a.hir.inner(t).unwrap_or(t);
                    a.hir
                        .adt_of(t)
                        .map(|(adt, _)| Target::Adt(adt))
                        .or_else(|| a.hir.dyn_of(t).map(|d| Target::Trait(d.trait_)))
                })
            }
        };
        match target {
            Some(t) => self.target_location(pi, t),
            None => Ok(Value::Null),
        }
    }

    fn target_location(&self, pi: usize, t: Target) -> Result<Value, (i64, String)> {
        let a = self.analysis(pi);
        Ok(a.def_of(t).and_then(|(f, r)| self.location(a, f, r)).unwrap_or(Value::Null))
    }

    /// The target at a request's position, and the analysis.
    fn target_at(&mut self, params: &Value) -> Result<Option<(usize, usize, Target)>, (i64, String)> {
        let (pi, fi, offset) = self.locate(params)?;
        Ok(self.analysis(pi).occ_at(fi, offset).map(|o| (pi, fi, o.target)))
    }

    /// A call or type hierarchy item for `target`.
    fn hierarchy_item(&self, a: &Analysis, target: Target) -> Option<Value> {
        let (file, name) = a.def_of(target)?;
        let decl = a.decl_node(file, name).map_or(name, |d| d.text_range());
        let (label, kind) = match target {
            Target::Func(f) => {
                let def = a.hir.func(f);
                let kind = if matches!(def.kind, dovy_hir::FuncKind::Free) { 12 } else { 6 };
                (def.name.clone(), kind)
            }
            Target::Adt(adt) => {
                let kind = match a.hir.adt(adt).kind {
                    dovy_hir::AdtKind::Class => 5,
                    dovy_hir::AdtKind::Value => 23,
                    dovy_hir::AdtKind::Enum => 10,
                };
                (analysis::short(&a.hir.adt(adt).name).to_string(), kind)
            }
            Target::Trait(t) => (analysis::short(&a.hir.trait_def(t).name).to_string(), 11),
            _ => return None,
        };
        Some(json!({
            "name": label,
            "kind": kind,
            "detail": a.describe(target),
            "uri": self.file_uri(a, file)?,
            "range": self.range_json(a, file, decl),
            "selectionRange": self.range_json(a, file, name),
        }))
    }

    fn prepare_hierarchy(&mut self, params: &Value, types: bool) -> Result<Value, (i64, String)> {
        let Some((pi, _, target)) = self.target_at(params)? else { return Ok(Value::Null) };
        let a = self.analysis(pi);
        let target = match target {
            Target::Func(f) if !types => match a.hir.func(f).kind {
                dovy_hir::FuncKind::Ctor { adt } => Target::Adt(adt),
                _ => target,
            },
            Target::Adt(_) | Target::Trait(_) if types => target,
            Target::Adt(adt) if !types => {
                let ctor = a.hir.adt(adt).ctor;
                if a.hir.funcs.get(ctor.0 as usize).is_some_and(|c| c.kind == dovy_hir::FuncKind::Ctor { adt }) {
                    Target::Func(ctor)
                } else {
                    return Ok(Value::Null);
                }
            }
            _ => return Ok(Value::Null),
        };
        Ok(self.hierarchy_item(a, target).map_or(Value::Null, |i| json!([i])))
    }

    /// The target an item from `prepare_hierarchy` names, found again in
    /// the latest check.
    fn item_target(&mut self, params: &Value) -> Result<Option<(usize, Target)>, (i64, String)> {
        let item = &params["item"];
        let at = json!({ "textDocument": { "uri": item["uri"] }, "position": item["selectionRange"]["start"] });
        Ok(self.target_at(&at).ok().flatten().map(|(pi, _, t)| (pi, t)))
    }

    fn calls(&mut self, params: &Value, incoming: bool) -> Result<Value, (i64, String)> {
        let Some((pi, target)) = self.item_target(params)? else { return Ok(json!([])) };
        let a = self.analysis(pi);
        let f = match target {
            Target::Func(f) => f,
            Target::Adt(adt) => a.hir.adt(adt).ctor,
            _ => return Ok(json!([])),
        };
        let found = if incoming { a.calls_to(f) } else { a.calls_from(f) };
        // Grouped by the other function, in order of first appearance.
        let mut groups: Vec<(dovy_hir::FuncId, usize, Vec<TextRange>)> = Vec::new();
        for (g, file, range) in found {
            match groups.iter_mut().find(|x| x.0 == g) {
                Some(x) => x.2.push(range),
                None => groups.push((g, file, vec![range])),
            }
        }
        let out: Vec<Value> = groups
            .into_iter()
            .filter_map(|(g, file, ranges)| {
                let item = self.hierarchy_item(a, Target::Func(g))?;
                let ranges: Vec<Value> = ranges.iter().map(|r| self.range_json(a, file, *r)).collect();
                Some(if incoming {
                    json!({ "from": item, "fromRanges": ranges })
                } else {
                    json!({ "to": item, "fromRanges": ranges })
                })
            })
            .collect();
        Ok(Value::Array(out))
    }

    fn types(&mut self, params: &Value, up: bool) -> Result<Value, (i64, String)> {
        let Some((pi, target)) = self.item_target(params)? else { return Ok(json!([])) };
        let a = self.analysis(pi);
        let found = if up { a.supertypes(target) } else { a.subtypes(target) };
        Ok(Value::Array(found.into_iter().filter_map(|t| self.hierarchy_item(a, t)).collect()))
    }

    fn implementation(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let Some((pi, _, target)) = self.target_at(params)? else { return Ok(json!([])) };
        let a = self.analysis(pi);
        let found: Vec<Value> = a
            .implementations(target)
            .into_iter()
            .filter_map(|t| a.def_of(t))
            .filter_map(|(f, r)| self.location(a, f, r))
            .collect();
        Ok(Value::Array(found))
    }

    fn code_actions(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let (pi, fi, _) = self.locate(params)?;
        let a = self.analysis(pi);
        let f = &a.files[fi];
        let r = &params["range"];
        let start = offset_of(&f.lines, &f.text, &r["start"], self.enc);
        let end = offset_of(&f.lines, &f.text, &r["end"], self.enc).max(start);
        let range = TextRange::new(TextSize::from(start as u32), TextSize::from(end as u32));
        let only: Vec<&str> = params["context"]["only"]
            .as_array()
            .map(|o| o.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let fits = |kind: &str| {
            // What changes the whole file is asked for by its kind.
            if only.is_empty() {
                return !kind.starts_with("source.");
            }
            only.iter().any(|k| kind == *k || kind.starts_with(&format!("{k}.")))
        };
        let mut found = actions::actions(a, &self.projects[pi].problems, fi, range);
        found.retain(|x| fits(x.kind));
        for x in found.iter_mut().filter(|x| !x.tests.is_empty()) {
            let p = &mut self.projects[pi];
            let kept = p.removable(fi, &x.tests, false).tests;
            if kept.len() < x.tests.len() {
                x.edits = p.without(fi, &kept);
            }
        }
        found.retain(|x| !x.edits.is_empty());
        let a = self.analysis(pi);
        let problems = &self.projects[pi].problems;
        let mut out = Vec::new();
        for action in found {
            let mut changes: HashMap<String, Vec<Value>> = HashMap::new();
            for (file, range, text) in &action.edits {
                let Some(uri) = self.file_uri(a, *file) else { continue };
                changes
                    .entry(uri)
                    .or_default()
                    .push(json!({ "range": self.range_json(a, *file, *range), "newText": text }));
            }
            let mut v = json!({ "title": action.title, "kind": action.kind, "edit": { "changes": changes } });
            if let Some(i) = action.problem {
                v["diagnostics"] = json!([problem_json(&a.files[problems[i].file], &problems[i], self.enc)]);
            }
            if action.preferred {
                v["isPreferred"] = json!(true);
            }
            out.push(v);
        }
        Ok(Value::Array(out))
    }

    fn inlay_hints(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let (pi, fi, _) = self.locate(params)?;
        let a = self.analysis(pi);
        let f = &a.files[fi];
        let r = &params["range"];
        let range = if r.is_null() {
            TextRange::up_to(TextSize::from(f.text.len() as u32))
        } else {
            let start = offset_of(&f.lines, &f.text, &r["start"], self.enc);
            let end = offset_of(&f.lines, &f.text, &r["end"], self.enc).max(start);
            TextRange::new(TextSize::from(start as u32), TextSize::from(end as u32))
        };
        let place = |at: TextSize| {
            let (line, character) = f.lines.position(&f.text, at.into(), self.enc);
            json!({ "line": line, "character": character })
        };
        let checks = proofs::hints(a, fi, range).into_iter().map(|(at, label, why)| {
            json!({
                "position": place(at),
                "label": label,
                "tooltip": { "kind": "markdown", "value": why },
                "paddingLeft": true,
            })
        });
        let hints: Vec<Value> = a
            .inlay_hints(fi, range)
            .into_iter()
            .map(|(at, label, ty)| {
                json!({
                    "position": place(at),
                    "label": label,
                    "kind": if ty { 1 } else { 2 },
                    "paddingRight": !ty,
                })
            })
            .chain(checks)
            .collect();
        Ok(Value::Array(hints))
    }

    fn references(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let Some((pi, _, target)) = self.target_at(params)? else { return Ok(json!([])) };
        let declaration = params["context"]["includeDeclaration"].as_bool().unwrap_or(true);
        let a = self.analysis(pi);
        let found: Vec<Value> = a
            .same_name(target)
            .into_iter()
            .filter(|o| declaration || !o.def)
            .filter_map(|o| self.location(a, o.file, o.range))
            .collect();
        let mut found = found;
        if let Target::Field(adt, index) = target {
            found.extend(self.field_key_uses(pi, adt, index));
        }
        Ok(Value::Array(found))
    }

    fn highlights(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let Some((pi, fi, target)) = self.target_at(params)? else { return Ok(json!([])) };
        let a = self.analysis(pi);
        let found: Vec<Value> = a
            .same_name(target)
            .into_iter()
            .filter(|o| o.file == fi)
            .map(|o| json!({ "range": self.range_json(a, fi, o.range), "kind": if o.def { 3 } else { 2 } }))
            .collect();
        Ok(Value::Array(found))
    }

    fn prepare_rename(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let (pi, fi, offset) = self.locate(params)?;
        let a = self.analysis(pi);
        match a.occ_at(fi, offset) {
            Some(o) if self.renamable(a, o.target) => {
                Ok(json!({ "range": self.range_json(a, fi, o.range), "placeholder": a.text(fi, o.range) }))
            }
            _ => Ok(Value::Null),
        }
    }

    /// Whether `target` is declared in the program, not in the library, and
    /// implements no member of the library's.
    fn renamable(&self, a: &Analysis, target: Target) -> bool {
        let own = |(f, _): (usize, TextRange)| a.files[f].user && a.files[f].path.is_some();
        a.def_of(target).is_some_and(own) && a.family(target).into_iter().filter_map(|t| a.def_of(t)).all(own)
    }

    fn rename(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let new = params["newName"].as_str().unwrap_or("").to_string();
        let valid = new.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
            && new.chars().all(|c| c.is_alphanumeric() || c == '_')
            && SyntaxKind::from_keyword(&new).is_none();
        if !valid {
            return Err((REQUEST_FAILED, format!("`{new}` is not a name")));
        }
        let Some((pi, _, target)) = self.target_at(params)? else {
            return Err((REQUEST_FAILED, "there is no name here to rename".into()));
        };
        let a = self.analysis(pi);
        if !self.renamable(a, target) {
            return Err((REQUEST_FAILED, "this is declared by the standard library, which cannot be renamed".into()));
        }
        self.tried_rename(pi, target, &new)
    }

    /// The edits that rename `target`, or the first error they bring: the
    /// program is checked with them first, unless that takes too long.
    fn tried_rename(&mut self, pi: usize, target: Target, new: &str) -> Result<Value, (i64, String)> {
        let changes = self.field_rename(pi, target, new);
        let places: Vec<_> = self.analysis(pi).renamed(target).into_iter().map(|o| (o.file, o.range)).collect();
        match self.projects[pi].renames(&places, new) {
            trial::Renames::Goes => {}
            trial::Renames::Breaks(at) => {
                return Err((REQUEST_FAILED, format!("the program does not compile with the name `{new}`: {at}")));
            }
            trial::Renames::Untried => {
                let message = "The program was not checked with the new name, because its check takes more than \
                               2 seconds: build it after the rename.";
                self.notify("window/showMessage", json!({ "type": 2, "message": message }));
            }
        }
        Ok(json!({ "changes": changes }))
    }

    fn format(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let key = doc_key(params).ok_or((INVALID_PARAMS, "no document".to_string()))?;
        let Some(doc) = self.docs.get(&key) else { return Ok(Value::Null) };
        let script = self
            .projects
            .iter()
            .any(|p| p.paths.iter().zip(&p.unit.files).any(|(x, f)| x.as_ref() == Some(&key) && f.script));
        let formatted = if script {
            dovy_syntax::format::format_snippet(&doc.text)
        } else {
            dovy_syntax::format::format(&doc.text)
        };
        let Ok(out) = formatted else { return Ok(Value::Null) };
        if out == doc.text {
            return Ok(json!([]));
        }
        // Of a selection, the lines it touches.
        let (start, end, text) = match params.get("range") {
            Some(r) => {
                let at = |which: &str, part: &str| r[which][part].as_u64().unwrap_or(0) as usize;
                let (first, mut last) = (at("start", "line"), at("end", "line"));
                if last > first && at("end", "character") == 0 {
                    last -= 1;
                }
                match ranges::formatted(&doc.text, &out, first, last) {
                    Some(found) if doc.text[found.0..found.1] != found.2 => found,
                    _ => return Ok(json!([])),
                }
            }
            None => (0, doc.text.len(), out),
        };
        let ix = LineIndex::new(&doc.text);
        let (sl, sc) = ix.position(&doc.text, start, self.enc);
        let (el, ec) = ix.position(&doc.text, end, self.enc);
        Ok(json!([{
            "range": { "start": { "line": sl, "character": sc }, "end": { "line": el, "character": ec } },
            "newText": text,
        }]))
    }

    fn document_symbols(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let key = doc_key(params).ok_or((INVALID_PARAMS, "no document".to_string()))?;
        let Some(doc) = self.docs.get(&key) else { return Ok(json!([])) };
        let parse = dovy_syntax::parse(&doc.text);
        let decls = analysis::collect_decls(&parse.syntax());
        let ix = LineIndex::new(&doc.text);
        let range = |r: TextRange| {
            let (sl, sc) = ix.position(&doc.text, r.start().into(), self.enc);
            let (el, ec) = ix.position(&doc.text, r.end().into(), self.enc);
            json!({ "start": { "line": sl, "character": sc }, "end": { "line": el, "character": ec } })
        };
        // Members go under their declaration.
        let mut nodes: Vec<Value> = decls
            .iter()
            .map(|d| {
                json!({
                    "name": d.name,
                    "kind": symbol_kind(d.kind, d.parent.map(|p| decls[p].kind)),
                    "range": range(d.range),
                    "selectionRange": range(d.name_range),
                    "children": [],
                })
            })
            .collect();
        for i in (0..decls.len()).rev() {
            if let Some(p) = decls[i].parent {
                let child = nodes[i].take();
                nodes[p]["children"].as_array_mut().unwrap().insert(0, child);
            }
        }
        let top: Vec<Value> =
            nodes.into_iter().zip(&decls).filter(|(_, d)| d.parent.is_none()).map(|(n, _)| n).collect();
        Ok(Value::Array(top))
    }

    fn workspace_symbols(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        self.refresh();
        let query = params["query"].as_str().unwrap_or("").to_lowercase();
        let mut out = Vec::new();
        for p in &self.projects {
            let Some(a) = &p.analysis else { continue };
            for (fi, decls) in a.decls.iter().enumerate() {
                if !a.files[fi].user {
                    continue;
                }
                for d in decls {
                    if d.name.to_lowercase().contains(&query)
                        && let Some(location) = self.location(a, fi, d.name_range)
                    {
                        let kind = symbol_kind(d.kind, d.parent.map(|p| decls[p].kind));
                        let container = d.parent.map(|p| decls[p].name.clone());
                        out.push(
                            json!({ "name": d.name, "kind": kind, "location": location, "containerName": container }),
                        );
                    }
                }
            }
        }
        Ok(Value::Array(out))
    }

    fn completion(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let (pi, fi, offset) = self.locate(params)?;
        Ok(self.completed(pi, completion::complete(self.analysis(pi), fi, offset)))
    }

    /// The completions while the program is being checked, from what the
    /// last check knew; none where that does not say enough.
    fn completion_meanwhile(&mut self, params: &Value) -> Option<Value> {
        let key = doc_key(params)?;
        let of = |p: &Project| p.paths.iter().position(|x| x.as_ref() == Some(&key));
        let (pi, fi) = self.projects.iter().enumerate().find_map(|(i, p)| Some((i, of(p)?)))?;
        let text = self.docs.get(&key)?.text.clone();
        let p = &mut self.projects[pi];
        let a = p.analysis.as_mut()?;
        if a.files.get(fi)?.path.as_ref() != Some(&key) {
            return None;
        }
        if a.files[fi].text != text {
            a.follow(fi, &text);
        }
        let f = &a.files[fi];
        let offset = offset_of(&f.lines, &f.text, &params["position"], self.enc);
        let found = completion::complete(self.analysis(pi), fi, offset);
        (!found.unknown).then(|| self.completed(pi, found))
    }

    fn completed(&self, pi: usize, found: completion::Completions) -> Value {
        let a = self.analysis(pi);
        let mut seen = HashSet::new();
        let items: Vec<Value> = found
            .items
            .into_iter()
            .filter(|i| seen.insert((i.label.clone(), i.import.as_ref().map(|_| i.detail.clone()))))
            .map(|i| {
                let kind = match i.kind {
                    Member::Field => 5,
                    Member::Method => 2,
                    Member::Local => 6,
                    Member::Function => 3,
                    Member::Type => 7,
                    Member::Trait => 8,
                    Member::Keyword => 14,
                    Member::Module => 9,
                    Member::Variant => 20,
                };
                // The values at hand, then what is in scope, then what an import
                // adds. Every item says its place: an editor may put the ones
                // that say none last.
                let place = match (&i.import, i.kind) {
                    (Some(_), _) => "2",
                    (None, Member::Local | Member::Field) => "0",
                    _ => "1",
                };
                let mut v = json!({ "label": i.label, "kind": kind, "detail": i.detail, "sortText": place });
                if let Some(text) = i.insert {
                    v["insertText"] = json!(text);
                }
                if let Some(text) = i.snippet.filter(|_| self.snippets) {
                    // Where nothing is left to fill in, it is plain text.
                    if text.contains('$') {
                        v["insertTextFormat"] = json!(2);
                    }
                    v["insertText"] = json!(text);
                }
                if let Some(d) = i.docs {
                    v["documentation"] = json!({ "kind": "markdown", "value": d });
                }
                if let Some((file, range, text)) = i.import {
                    v["additionalTextEdits"] = json!([{ "range": self.range_json(a, file, range), "newText": text }]);
                }
                v
            })
            .collect();
        json!({ "isIncomplete": found.more, "items": items })
    }

    fn folding_ranges(&self, params: &Value) -> Value {
        let Some(doc) = doc_key(params).and_then(|k| self.docs.get(&k)) else { return json!([]) };
        let folds = ranges::folding(&doc.text).into_iter().map(|f| {
            let mut v = json!({ "startLine": f.start, "endLine": f.end });
            if let Some(kind) = f.kind {
                v["kind"] = json!(kind);
            }
            v
        });
        Value::Array(folds.collect())
    }

    fn selection_ranges(&self, params: &Value) -> Value {
        let Some(doc) = doc_key(params).and_then(|k| self.docs.get(&k)) else { return json!([]) };
        let parse = dovy_syntax::parse(&doc.text);
        let ix = LineIndex::new(&doc.text);
        let place = |at: usize| {
            let (line, character) = ix.position(&doc.text, at, self.enc);
            json!({ "line": line, "character": character })
        };
        let at = |p: &Value| {
            let around = ranges::around(&parse.syntax(), offset_of(&ix, &doc.text, p, self.enc));
            around.into_iter().rev().fold(Value::Null, |parent, r| {
                let mut v = json!({ "range": { "start": place(r.start().into()), "end": place(r.end().into()) } });
                if !parent.is_null() {
                    v["parent"] = parent;
                }
                v
            })
        };
        Value::Array(params["positions"].as_array().into_iter().flatten().map(at).collect())
    }

    fn signature_help(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let (pi, fi, offset) = self.locate(params)?;
        let a = self.analysis(pi);
        let at = TextSize::from(offset as u32);
        let Some((_, args, func)) = completion::call_at(a, fi, offset) else { return Ok(Value::Null) };
        let active = args
            .children_with_tokens()
            .filter_map(|e| e.into_token())
            .filter(|t| t.kind() == SyntaxKind::COMMA && t.text_range().end() <= at)
            .count();
        let labels = a.param_labels(func);
        let signature = a.signature(func);
        let parameters: Vec<Value> = labels.iter().map(|l| json!({ "label": l })).collect();
        let docs = a.def_of(Target::Func(func)).and_then(|(f, r)| a.docs(f, r));
        let contract = dovy_hir::facts_report::contract_of(&a.hir, func);
        let contract = (!contract.is_empty()).then(|| format!("```dovy\n{}\n```", contract.join("\n")));
        let docs = contract.into_iter().chain(docs).reduce(|a, b| format!("{a}\n\n{b}"));
        let mut sig = json!({ "label": signature, "parameters": parameters, "activeParameter": active });
        if let Some(d) = docs {
            sig["documentation"] = json!({ "kind": "markdown", "value": d });
        }
        Ok(json!({ "signatures": [sig], "activeSignature": 0, "activeParameter": active }))
    }

    fn semantic_tokens(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let (pi, fi, _) = self.locate(params)?;
        let a = self.analysis(pi);
        let f = &a.files[fi];
        let modifiers = |o: &analysis::Occ| {
            (if o.def { semantic::DECLARATION } else { 0 })
                | (if a.read_only(o.target) { semantic::READONLY } else { 0 })
        };
        let occs: HashMap<TextRange, (u32, u32)> =
            a.occs.iter().filter(|o| o.file == fi).map(|o| (o.range, (a.token_kind(o.target), modifiers(o)))).collect();
        let mut data: Vec<u32> = Vec::new();
        let (mut last_line, mut last_col) = (0u32, 0u32);
        for t in f.parse.syntax().descendants_with_tokens().filter_map(|e| e.into_token()) {
            let kind = t.kind();
            let r = t.text_range();
            let (ty, modifiers) = if let Some(&(ty, modifiers)) = occs.get(&r) {
                (ty, modifiers)
            } else if kind.is_keyword()
                || (kind.is_contextual_keyword()
                    && t.parent().is_some_and(|p| p.kind() != SyntaxKind::NAME_REF && p.kind() != SyntaxKind::NAME))
            {
                (semantic::KEYWORD, 0)
            } else {
                match kind {
                    SyntaxKind::COMMENT | SyntaxKind::DOC_COMMENT => (semantic::COMMENT, 0),
                    SyntaxKind::STR_OPEN
                    | SyntaxKind::STR_TEXT
                    | SyntaxKind::STR_CLOSE
                    | SyntaxKind::RAW_STRING
                    | SyntaxKind::CHAR => (semantic::STRING, 0),
                    SyntaxKind::INT_NUMBER | SyntaxKind::FLOAT_NUMBER | SyntaxKind::DURATION => (semantic::NUMBER, 0),
                    _ => continue,
                }
            };
            // A token over several lines is sent line by line.
            let mut start: usize = r.start().into();
            let end: usize = r.end().into();
            while start < end {
                let line_end = f.text[start..end].find('\n').map_or(end, |i| start + i);
                if line_end > start {
                    let (line, col) = f.lines.position(&f.text, start, self.enc);
                    let len = lines::width(&f.text[start..line_end], self.enc);
                    let delta_col = if line == last_line { col - last_col } else { col };
                    data.extend([line - last_line, delta_col, len, ty, modifiers]);
                    (last_line, last_col) = (line, col);
                }
                start = line_end + 1;
            }
        }
        Ok(json!({ "data": data }))
    }
}

/// A project, or a single file, checked as the editor checks it, with its
/// problems (the checker's and the lints): what `dovy fix` and
/// `dovy check --json` read.
pub fn analyze(key: &Path) -> Result<(Analysis, Vec<actions::Problem>), String> {
    let p = checked(key)?;
    Ok((p.analysis.ok_or("the project was not checked")?, p.problems))
}

/// The same, with the useless tests of each file that `wanted` picks and
/// that can go, and the edits that remove them.
/// With `sure`, the program surely does the same without them.
#[allow(clippy::type_complexity)]
pub fn analyze_without_tests(
    key: &Path,
    sure: bool,
    wanted: impl Fn(&Analysis, &[actions::Problem], usize) -> bool,
) -> Result<(Analysis, Vec<actions::Problem>, Vec<(trial::Removable, Vec<actions::Edit>)>), String> {
    let mut p = checked(key)?;
    let a = p.analysis.as_ref().ok_or("the project was not checked")?;
    let mut tests: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for (i, x) in p.problems.iter().enumerate() {
        if x.code == Some("known-condition") && wanted(a, &p.problems, i) {
            tests.entry(x.file).or_default().push(i);
        }
    }
    let mut out = Vec::new();
    for (file, all) in tests {
        let found = p.removable(file, &all, sure);
        let edits = p.without(file, &found.tests);
        out.push((found, edits));
    }
    Ok((p.analysis.ok_or("the project was not checked")?, p.problems, out))
}

fn checked(key: &Path) -> Result<Project, String> {
    let single = key.is_file();
    let key = if single { key.to_path_buf() } else { canonical(key) };
    let mut server = Server::new(Box::new(std::io::sink()));
    server.projects.push(load(&key, single)?);
    server.check(0);
    Ok(server.projects.remove(0))
}

impl Job {
    /// Check the program.
    fn run(mut self) -> Checked {
        let start = std::time::Instant::now();
        let (hir, diags) = trial::check(&mut self.session, &self.migrations, &self.texts);
        let took = start.elapsed();
        let parses = self.session.parses();
        let mut files = Vec::new();
        for ((f, text), parse) in self.files.into_iter().zip(self.texts).zip(&parses) {
            files.push(analysis::File {
                path: f.path,
                display: f.display,
                lines: LineIndex::new(&text),
                text,
                parse: parse.clone(),
                user: f.user,
                script: f.script,
            });
        }
        files.push(analysis::File {
            path: None,
            display: crate::PRELUDE_NAME.to_string(),
            text: dovy_hir::PRELUDE.to_string(),
            lines: LineIndex::new(dovy_hir::PRELUDE),
            parse: parses.last().cloned().unwrap_or_else(|| dovy_syntax::parse(dovy_hir::PRELUDE)),
            user: false,
            script: false,
        });
        let mut analysis = Analysis::new(files, hir, diags);
        analysis.deps = self.deps;
        let meta = (!self.single).then(|| {
            let source = |f: &analysis::File| crate::config::meta::Source {
                root: f.parse.syntax(),
                library: f.display.starts_with("<std>/"),
            };
            let srcs: Vec<crate::config::meta::Source> = analysis.files.iter().map(source).collect();
            crate::config::meta::collect(&analysis.hir, &srcs)
        });
        let problems = actions::problems(&analysis);
        Checked { session: self.session, analysis, problems, meta, took }
    }
}

/// Load a project, or a single file.
fn load(key: &Path, single: bool) -> Result<Project, String> {
    // With the test files and the dev-dependencies, as `dovy test` loads it.
    let deps = crate::project::DepOptions { dev: !single, ..crate::deps_options() };
    let unit = crate::project::load(Some(key), crate::targets::host_triple(), &std::env::temp_dir(), &deps)?;
    let paths: Vec<Option<PathBuf>> =
        unit.files.iter().map(|f| (!f.display.starts_with('<')).then(|| canonical(&f.path))).collect();
    let texts: Vec<String> = unit.files.iter().map(|f| f.text.clone()).collect();
    let imports = imported(&unit, &texts);
    let mut session = dovy_hir::incremental::Session::new();
    session.only_checks = true;
    dovy_hir::facts_report::keep_known();
    Ok(Project {
        key: key.to_path_buf(),
        single,
        unit,
        paths,
        imports,
        session,
        analysis: None,
        problems: Vec::new(),
        tried: HashMap::new(),
        took: std::time::Duration::ZERO,
        dirty: true,
        published: HashSet::new(),
        meta: crate::config::Meta::default(),
        config_dirty: true,
    })
}

/// Choose the standard library's packages again, from the imports of
/// the texts the editor has (`dovy` adds those a program imports).
fn restd(p: &mut Project, texts: &[String]) {
    let unit = &mut p.unit;
    let own = unit.files.iter().take_while(|f| !f.display.starts_with("<std>/")).count();
    unit.files.truncate(own);
    unit.file_scope.truncate(own.min(unit.file_scope.len()));
    unit.scopes.retain(|s| s.prefix != "std");
    for s in &mut unit.scopes {
        s.deps.retain(|(_, v)| !v.starts_with("std."));
    }
    let saved: Vec<String> = unit.files.iter().map(|f| f.text.clone()).collect();
    for (f, t) in unit.files.iter_mut().zip(texts) {
        f.text = t.clone();
    }
    crate::stdlib::add(unit);
    for (f, t) in unit.files.iter_mut().zip(saved) {
        f.text = t;
    }
    p.paths = unit.files.iter().map(|f| (!f.display.starts_with('<')).then(|| canonical(&f.path))).collect();
}

/// The packages the program's files import (the standard library's come
/// with them).
fn imported(unit: &crate::project::Unit, texts: &[String]) -> Vec<String> {
    let mut out: Vec<String> = unit
        .files
        .iter()
        .zip(texts)
        .filter(|(f, _)| !f.display.starts_with('<'))
        .flat_map(|(_, t)| {
            t.lines().filter_map(|l| {
                let l = l.trim_start();
                let l = l.strip_prefix("pub ").map_or(l, str::trim_start);
                let rest = l.strip_prefix("import ")?.trim_start();
                let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
                Some(rest[..end].to_string())
            })
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

fn diagnostic(
    ix: &LineIndex,
    text: &str,
    range: TextRange,
    message: &str,
    help: Option<&str>,
    severity: u32,
    enc: Encoding,
) -> Value {
    let (sl, sc) = ix.position(text, range.start().into(), enc);
    let (el, ec) = ix.position(text, range.end().into(), enc);
    let message = match help {
        Some(h) => format!("{message}\nhelp: {h}"),
        None => message.to_string(),
    };
    json!({
        "range": { "start": { "line": sl, "character": sc }, "end": { "line": el, "character": ec } },
        "severity": severity,
        "source": "dovy",
        "message": message,
    })
}

fn problem_json(f: &analysis::File, p: &actions::Problem, enc: Encoding) -> Value {
    let mut v = diagnostic(&f.lines, &f.text, p.range, &p.message, p.help.as_deref(), p.severity, enc);
    if let Some(code) = p.code {
        v["code"] = json!(code);
    }
    if p.unnecessary {
        v["tags"] = json!([1]);
    }
    v
}

/// The protocol's `SymbolKind` of a declaration.
fn symbol_kind(kind: SyntaxKind, parent: Option<SyntaxKind>) -> u32 {
    use SyntaxKind::*;
    match kind {
        FUN_DECL if parent.is_some() => 6,
        FUN_DECL => 12,
        CLASS_DECL => 5,
        VALUE_DECL => 23,
        ENUM_DECL => 10,
        TRAIT_DECL => 11,
        FIELD | BODY_FIELD | VARIANT_FIELD => 8,
        PROPERTY => 7,
        VARIANT => 22,
        CONST_DECL => 14,
        LET_DECL => 13,
        TYPE_ALIAS => 26,
        EXTEND_DECL => 3,
        _ => 13,
    }
}

fn doc_key(params: &Value) -> Option<PathBuf> {
    uri_to_path(params["textDocument"]["uri"].as_str()?).map(|p| canonical(&p))
}

fn offset_of(ix: &LineIndex, text: &str, pos: &Value, enc: Encoding) -> usize {
    let line = pos["line"].as_u64().unwrap_or(0) as u32;
    let col = pos["character"].as_u64().unwrap_or(0) as u32;
    ix.offset(text, line, col, enc)
}

/// A path the same file always has, whatever links led to it.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The path of a `file:` URI.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // `file://host/path` names another machine; only local files are read.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let path = String::from_utf8(out).ok()?;
    // `/C:/Users/...` on Windows.
    if cfg!(windows) {
        let trimmed = path.strip_prefix('/').unwrap_or(&path);
        if trimmed.as_bytes().get(1) == Some(&b':') {
            return Some(PathBuf::from(trimmed.replace('/', "\\")));
        }
    }
    Some(PathBuf::from(path))
}

/// The `file:` URI of a path.
pub fn path_to_uri(path: &Path) -> String {
    let s = path.to_string_lossy();
    // Windows' verbatim paths, `\\?\C:\..` and `\\?\UNC\server\..`, as
    // the plain paths editors know.
    let s = match s.strip_prefix(r"\\?\UNC\") {
        Some(unc) => format!(r"\\{unc}"),
        None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
    };
    let s = s.replace('\\', "/");
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_round_trip() {
        let p = Path::new("/home/me/my project/src/é.dovy");
        let uri = path_to_uri(p);
        assert_eq!(uri, "file:///home/me/my%20project/src/%C3%A9.dovy");
        assert_eq!(uri_to_path(&uri).unwrap(), p);
        assert_eq!(uri_to_path("file:///a/b%2Bc.dovy").unwrap(), Path::new("/a/b+c.dovy"));
        assert!(uri_to_path("untitled:Untitled-1").is_none());
    }

    #[test]
    fn short_names() {
        assert_eq!(analysis::short("Point.sum"), "sum");
        assert_eq!(analysis::short("List<a.B>.second"), "second");
        assert_eq!(analysis::short("main"), "main");
    }
}
