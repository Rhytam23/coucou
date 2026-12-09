// Memory on Windows and Linux: search over the user's past Claude Code sessions.
//
// The memory is Coucou Brain (brain/, TypeScript, SQLite full-text index), the same program as the Mac's. It is not
// part of this app's bundle (its SQLite module is native and must match the Node that installed it): the user installs
// it once with `npm install -g coucou-brain`, as on the Mac, and this app runs it on demand, with no window, as a
// child process that reads its answer and ends. Nothing runs in the background and nothing listens: with Memory off
// (the default) no program is ever started. The text of the sessions stays on this computer; brain makes no network
// call to search or to index. The graph, the Mochis and the cloud are the Mac's and are not run here.
//
// What this file does: find Node and brain, build the command lines (a search never reaches a shell: the query is
// one argument after `--`), run them with a time limit and a cap on what they may print, and turn brain's JSON into
// what the Memory page and, cut shorter, the phone get.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State, WebviewWindow};

use crate::phone_link::hub::MemoryItem;
use crate::{log, platform, settings, Shared};

const MIN_QUERY_CHARS: usize = 3;
const MAX_QUERY_CHARS: usize = 200;
/// What a search asks brain for, per page.
const PAGE: usize = 20;
const SEARCH_TIMEOUT: Duration = Duration::from_secs(20);
const INDEX_TIMEOUT: Duration = Duration::from_secs(20 * 60);
/// More than this on brain's standard output is not a search answer.
const MAX_OUTPUT: usize = 2_000_000;

// ── Finding brain ─────────────────────────────────────────────────────────────

/// Where `npm install -g coucou-brain` puts it, and the folders a copy next to the app could be in, best first.
/// `get` reads an environment variable (replaced in tests).
pub fn brain_dirs(get: &dyn Fn(&str) -> Option<OsString>, home: Option<&Path>, exe_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(own) = get("COUCOU_BRAIN_DIR").filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(own));
    }
    if let Some(appdata) = get("APPDATA").filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(appdata).join("npm").join("node_modules").join("coucou-brain"));
    }
    if let Some(home) = home {
        dirs.push(home.join(".npm-global").join("lib").join("node_modules").join("coucou-brain"));
        dirs.push(home.join(".volta").join("tools").join("shared").join("coucou-brain").join("lib").join("node_modules").join("coucou-brain"));
    }
    for root in ["/usr/local/lib/node_modules", "/usr/lib/node_modules", "/opt/homebrew/lib/node_modules"] {
        dirs.push(Path::new(root).join("coucou-brain"));
    }
    if let Some(exe_dir) = exe_dir {
        dirs.push(exe_dir.join("brain"));
        dirs.push(exe_dir.join("resources").join("brain"));
    }
    dirs
}

/// Node and brain's `cli.js`, as found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brain {
    pub node: PathBuf,
    pub cli: PathBuf,
}

/// The Node to run brain with: the one that built it (`dist/node-path`, which can load its SQLite module), else the
/// first `node` on the PATH. Never a different Node when the pinned one is there.
pub fn pick_node(pinned: Option<&str>, on_path: Option<PathBuf>, is_file: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let pinned = pinned.map(|p| PathBuf::from(p.trim())).filter(|p| !p.as_os_str().is_empty() && p.is_absolute() && is_file(p));
    pinned.or(on_path)
}

pub fn find_brain() -> Option<Brain> {
    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
    let dirs = brain_dirs(&|k| std::env::var_os(k), home.as_deref(), exe_dir.as_deref());
    let cli = dirs.iter().map(|d| d.join("dist").join("cli.js")).find(|c| c.is_file())?;
    let pinned = std::fs::read_to_string(cli.with_file_name("node-path")).ok();
    let node = pick_node(pinned.as_deref(), platform::find_on_path("node"), &|p| p.is_file())?;
    Some(Brain { node, cli })
}

// ── Command lines ─────────────────────────────────────────────────────────────

/// A query as brain gets it: control characters are spaces, trimmed, at most MAX_QUERY_CHARS characters; None when it
/// is shorter than brain's own minimum.
pub fn clean_query(query: &str) -> Option<String> {
    let spaced: String = query.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let q: String = spaced.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_QUERY_CHARS).collect();
    (q.chars().count() >= MIN_QUERY_CHARS).then_some(q)
}

/// `brain search --json --limit N --offset M -- <query>`. The query comes after `--`, so one that starts with a dash is
/// a search, never an option.
pub fn search_args(query: &str, limit: usize, offset: usize) -> Vec<String> {
    ["search", "--json", "--limit", &limit.to_string(), "--offset", &offset.to_string(), "--source", "code", "--", query].map(String::from).to_vec()
}

/// Indexing the text of the sessions: no model, no graph (the graph is the Mac's).
pub fn index_args() -> Vec<String> {
    ["index", "--no-graph"].map(String::from).to_vec()
}

// ── Running it ────────────────────────────────────────────────────────────────

#[derive(Debug, PartialEq, Eq)]
pub enum RunError {
    Start,
    Timeout,
    TooMuch,
    Exit,
}

/// Runs `node cli.js <args>` with no window, no input and a time limit; what it prints is read up to MAX_OUTPUT.
fn run(brain: &Brain, args: &[String], limit: Duration) -> Result<Vec<u8>, RunError> {
    let mut cmd = Command::new(&brain.node);
    cmd.arg(&brain.cli).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    platform::no_console(&mut cmd);
    let mut child = cmd.spawn().map_err(|_| RunError::Start)?;
    let mut out = child.stdout.take().ok_or(RunError::Start)?;
    // Read on a thread: a program that prints a lot would otherwise fill the pipe and stop.
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut out).take(MAX_OUTPUT as u64 + 1).read_to_end(&mut buf);
        buf
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= limit => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(RunError::Timeout);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => return Err(RunError::Exit),
        }
    };
    let buf = reader.join().map_err(|_| RunError::Exit)?;
    if buf.len() > MAX_OUTPUT {
        return Err(RunError::TooMuch);
    }
    if !status.success() {
        return Err(RunError::Exit);
    }
    Ok(buf)
}

// ── What brain says ───────────────────────────────────────────────────────────

/// One answer of `brain search --json`, as the Memory page shows it.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub date: String,
    /// `code` or `claude`.
    pub source: String,
    pub project: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchOut {
    pub total: usize,
    pub results: Vec<Hit>,
    /// `index_missing`, `query_too_short`, `off`, `not_installed`, `failed`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl SearchOut {
    fn failed(error: &str) -> SearchOut {
        SearchOut { error: Some(error.to_string()), ..SearchOut::default() }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawOut {
    total: usize,
    results: Vec<RawHit>,
    error: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawHit {
    id: String,
    titre: String,
    source: String,
    date: String,
    extrait: String,
    projet: String,
}

/// brain's JSON (French field names) into ours. A line that is not JSON, or has an error we do not know, is `failed`.
pub fn parse_search(bytes: &[u8]) -> SearchOut {
    let Ok(raw) = serde_json::from_slice::<RawOut>(bytes) else { return SearchOut::failed("failed") };
    if let Some(error) = raw.error {
        return SearchOut::failed(match error.as_str() {
            "index_missing" | "query_too_short" => error.as_str(),
            _ => "failed",
        });
    }
    let results = raw
        .results
        .into_iter()
        .filter(|r| !r.id.is_empty())
        .map(|r| Hit {
            id: r.id,
            title: r.titre,
            snippet: r.extrait,
            date: r.date,
            source: if r.source == "claude" { "claude".into() } else { "code".into() },
            project: r.projet,
        })
        .collect();
    SearchOut { total: raw.total, results, error: None }
}

fn search_with(brain: &Brain, query: &str, offset: usize) -> SearchOut {
    let Some(q) = clean_query(query) else { return SearchOut::failed("query_too_short") };
    match run(brain, &search_args(&q, PAGE, offset), SEARCH_TIMEOUT) {
        Ok(bytes) => parse_search(&bytes),
        Err(_) => SearchOut::failed("failed"),
    }
}

/// What a phone gets: the hits as hub items. Titles and snippets are cut again by the hub; the project and the id stay here.
pub fn phone_items(out: SearchOut) -> Result<Vec<MemoryItem>, &'static str> {
    match out.error.as_deref() {
        Some("index_missing") => Err("unavailable"),
        Some("query_too_short") => Err("bad_query"),
        Some(_) => Err("failed"),
        None => Ok(out.results.into_iter().map(|h| MemoryItem { title: h.title, snippet: h.snippet, date: h.date, source: h.source }).collect()),
    }
}

/// A phone's search. Only ever called while both switches are on (the hub checks them); brain missing or the index not
/// built is `unavailable`.
pub fn search_for_phone(query: &str) -> Result<Vec<MemoryItem>, &'static str> {
    let brain = find_brain().ok_or("unavailable")?;
    phone_items(search_with(&brain, query, 0))
}

// ── The Memory page ───────────────────────────────────────────────────────────

static INDEXING: AtomicBool = AtomicBool::new(false);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub enabled: bool,
    pub installed: bool,
    pub indexed: bool,
    pub indexing: bool,
}

/// Where brain keeps its index by default (`brainPath` in brain.config.json).
fn index_file() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join("CoucouBrain").join(".state").join("raw.db"))
}

fn status_of(enabled: bool) -> Status {
    Status {
        enabled,
        installed: enabled && find_brain().is_some(),
        indexed: enabled && index_file().is_some_and(|f| f.is_file()),
        indexing: INDEXING.load(Ordering::SeqCst),
    }
}

fn only_hub(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == crate::HUB_LABEL {
        Ok(())
    } else {
        Err("only the Coucou window may use the memory".into())
    }
}

#[tauri::command]
pub fn memory_status(shared: State<Shared>) -> Status {
    status_of(shared.settings.lock().unwrap().memory_enabled)
}

/// The switch on the Memory page. Off by default. Turning it off also ends what the phone could search, so the phones
/// are disconnected once and reconnect to be told.
#[tauri::command]
pub fn memory_set_enabled(
    app: AppHandle,
    window: WebviewWindow,
    link: State<crate::phone_link::PhoneLink>,
    shared: State<Shared>,
    enabled: bool,
) -> Result<Status, String> {
    only_hub(&window)?;
    let updated = {
        let mut current = shared.settings.lock().unwrap();
        current.memory_enabled = enabled;
        if let Err(err) = settings::save(&current) {
            log::line(format!("could not save settings: {err}"));
        }
        current.clone()
    };
    crate::phone_link::kick_phones(&link, "memory setting changed");
    log::line(format!("memory: {}", if enabled { "on" } else { "off" }));
    let _ = app.emit("settings-changed", updated);
    Ok(status_of(enabled))
}

/// Starts indexing the sessions in the background (a few seconds to a few minutes). `Status.indexing` says when it ends.
#[tauri::command]
pub fn memory_index(window: WebviewWindow, shared: State<Shared>) -> Result<Status, String> {
    only_hub(&window)?;
    if !shared.settings.lock().unwrap().memory_enabled {
        return Err("Memory is off".into());
    }
    let brain = find_brain().ok_or("Coucou Brain is not installed")?;
    if INDEXING.swap(true, Ordering::SeqCst) {
        return Ok(status_of(true)); // already running
    }
    std::thread::spawn(move || {
        let ended = run(&brain, &index_args(), INDEX_TIMEOUT);
        INDEXING.store(false, Ordering::SeqCst);
        log::line(format!("memory: indexing {}", if ended.is_ok() { "done" } else { "did not finish" })); // never what was indexed
    });
    Ok(status_of(true))
}

#[tauri::command]
pub async fn memory_search(window: WebviewWindow, shared: State<'_, Shared>, query: String, offset: usize) -> Result<SearchOut, String> {
    only_hub(&window)?;
    if !shared.settings.lock().unwrap().memory_enabled {
        return Ok(SearchOut::failed("off"));
    }
    let offset = offset.min(10_000);
    tauri::async_runtime::spawn_blocking(move || match find_brain() {
        Some(brain) => search_with(&brain, &query, offset),
        None => SearchOut::failed("not_installed"),
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v))
    }

    #[test]
    fn brain_is_looked_for_where_npm_puts_it() {
        let dirs = brain_dirs(&env(&[("APPDATA", r"C:\Users\me\AppData\Roaming")]), Some(Path::new("/home/me")), Some(Path::new("/opt/coucou")));
        assert_eq!(dirs[0], Path::new(r"C:\Users\me\AppData\Roaming").join("npm").join("node_modules").join("coucou-brain"));
        assert!(dirs.contains(&Path::new("/home/me").join(".npm-global").join("lib").join("node_modules").join("coucou-brain")));
        assert!(dirs.contains(&Path::new("/usr/local/lib/node_modules").join("coucou-brain")));
        assert_eq!(dirs.last().unwrap(), &Path::new("/opt/coucou").join("resources").join("brain"));
        // An explicit folder wins; an empty variable is nothing.
        let own = brain_dirs(&env(&[("COUCOU_BRAIN_DIR", "/work/brain"), ("APPDATA", "")]), None, None);
        assert_eq!(own[0], Path::new("/work/brain"));
        assert!(!own.iter().any(|d| d == &Path::new("").join("npm").join("node_modules").join("coucou-brain")));
    }

    #[test]
    fn the_node_that_built_brain_is_the_one_that_runs_it() {
        let on_path = Some(PathBuf::from("/usr/bin/node"));
        let exists = |_: &Path| true;
        let missing = |_: &Path| false;
        let abs = if cfg!(windows) { r"C:\node\node.exe" } else { "/opt/node/bin/node" };
        assert_eq!(pick_node(Some(&format!("{abs}\n")), on_path.clone(), &exists), Some(PathBuf::from(abs)));
        assert_eq!(pick_node(Some(abs), on_path.clone(), &missing), on_path, "a pinned Node that is gone");
        assert_eq!(pick_node(Some("node"), on_path.clone(), &exists), on_path, "a relative path is not taken");
        assert_eq!(pick_node(Some("  \n"), on_path.clone(), &exists), on_path);
        assert_eq!(pick_node(None, None, &exists), None);
    }

    #[test]
    fn a_query_is_one_clean_line_of_at_least_three_characters() {
        assert_eq!(clean_query("  fix the\nlogin\tbug  ").as_deref(), Some("fix the login bug"));
        assert_eq!(clean_query("ab"), None);
        assert_eq!(clean_query(" \n\u{0} "), None);
        assert_eq!(clean_query(&"é".repeat(500)).unwrap().chars().count(), MAX_QUERY_CHARS);
    }

    #[test]
    fn the_query_is_one_argument_after_the_dashes() {
        let args = search_args("--help; rm -rf /", 20, 40);
        assert_eq!(args[..8], ["search", "--json", "--limit", "20", "--offset", "40", "--source", "code"].map(String::from));
        assert_eq!(args[8], "--");
        assert_eq!(args[9], "--help; rm -rf /");
        assert_eq!(args.len(), 10);
        assert_eq!(index_args(), ["index", "--no-graph"].map(String::from));
    }

    const ANSWER: &str = r#"{"total":2,"results":[
        {"id":"7f3a","titre":"Fix the login bug","source":"code","date":"2026-12-01","extrait":"the token expires before the redirect","lien":"","projet":"coucou","nbMentions":3},
        {"id":"9b2c","titre":"Weekend plans","source":"claude","date":"2026-11-30","extrait":"a hike","lien":"claude.ai/chat/9b2c","projet":"","nbMentions":1},
        {"id":"","titre":"no id","source":"code","date":"","extrait":"x","lien":"","projet":"","nbMentions":1}]}"#;

    #[test]
    fn brains_answer_becomes_hits() {
        let out = parse_search(ANSWER.as_bytes());
        assert_eq!(out.error, None);
        assert_eq!(out.total, 2);
        assert_eq!(out.results.len(), 2, "a hit with no id is dropped");
        assert_eq!(out.results[0], Hit {
            id: "7f3a".into(), title: "Fix the login bug".into(), snippet: "the token expires before the redirect".into(),
            date: "2026-12-01".into(), source: "code".into(), project: "coucou".into(),
        });
        assert_eq!(out.results[1].source, "claude");
        let json = serde_json::to_value(&out).unwrap();
        assert_eq!(json["results"][0]["snippet"], "the token expires before the redirect");
        assert!(json.get("error").is_none());
    }

    #[test]
    fn what_is_not_an_answer_is_a_failure_and_known_errors_are_named() {
        assert_eq!(parse_search(b"not json").error.as_deref(), Some("failed"));
        assert_eq!(parse_search(b"").error.as_deref(), Some("failed"));
        assert_eq!(parse_search(br#"{"error":"index_missing","total":0,"results":[]}"#).error.as_deref(), Some("index_missing"));
        assert_eq!(parse_search(br#"{"error":"query_too_short","total":0,"results":[]}"#).error.as_deref(), Some("query_too_short"));
        assert_eq!(parse_search(br#"{"error":"<script>","total":0,"results":[]}"#).error.as_deref(), Some("failed"), "an unknown reason is not passed on");
        assert_eq!(parse_search(b"{}").total, 0);
    }

    #[test]
    fn the_phone_gets_titles_dates_and_snippets_and_nothing_about_the_project() {
        let items = phone_items(parse_search(ANSWER.as_bytes())).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0], MemoryItem { title: "Fix the login bug".into(), snippet: "the token expires before the redirect".into(), date: "2026-12-01".into(), source: "code".into() });
        assert_eq!(phone_items(SearchOut::failed("index_missing")), Err("unavailable"));
        assert_eq!(phone_items(SearchOut::failed("query_too_short")), Err("bad_query"));
        assert_eq!(phone_items(SearchOut::failed("failed")), Err("failed"));
    }

    #[test]
    fn off_means_nothing_is_ever_started() {
        // The commands that run a program all check the switch first; the Memory page's status says nothing is installed or
        // indexed while it is off, without looking.
        let status = status_of(false);
        assert!(!status.enabled && !status.installed && !status.indexed);
        let source = include_str!("memory.rs");
        let tail = |head: &str| source.split(head).nth(1).unwrap().split("\n}\n").next().unwrap().to_string();
        assert!(tail("pub fn memory_index(").contains("memory_enabled"));
        assert!(tail("pub async fn memory_search(").contains("memory_enabled"));
    }

    #[test]
    fn a_missing_program_is_an_error_not_a_hang() {
        let brain = Brain { node: PathBuf::from("coucou-no-such-node-xyz"), cli: PathBuf::from("cli.js") };
        assert_eq!(run(&brain, &[], Duration::from_secs(2)), Err(RunError::Start));
        assert_eq!(search_with(&brain, "login", 0).error.as_deref(), Some("failed"));
        assert_eq!(search_with(&brain, "a", 0).error.as_deref(), Some("query_too_short"));
    }
}
