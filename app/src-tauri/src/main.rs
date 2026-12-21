// muzio: Tauri shell over muzio-core. Commands are thin wrappers around `Session`.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use muzio_core::search::{Control, Query, Search};
use muzio_core::session::{Annotation, Children, ScopeSource, SignalTarget, TrackData, View};
use muzio_core::value::Radix;
use muzio_core::{ScopeBindingRule, Session};

#[derive(Default)]
struct App {
    session: Mutex<Option<Loaded>>,
    /// The search running on its own thread, if any: its id and control.
    search: Mutex<Option<(u64, Arc<Control>)>>,
    /// Track reads running on their own threads, by waveform row. Rows read together share one
    /// job (and its id and control).
    tracks: Mutex<std::collections::HashMap<String, (u64, Arc<Control>)>>,
    next_search: AtomicU64,
    /// Kept open: on X11 the program that copied serves the text to those who paste.
    clipboard: Mutex<Option<arboard::Clipboard>>,
}

impl App {
    /// Cancels the running search: a new one replaces it, and a reload or re-open would leave it
    /// reading a file that is no longer shown.
    fn cancel_search(&self) {
        if let Some((_, ctl)) = self.search.lock().unwrap().take() {
            ctl.cancel();
        }
    }

    /// The row no longer wants its read; the job stops once none of its rows wants it.
    fn cancel_track(&self, key: &str) {
        let mut tracks = self.tracks.lock().unwrap();
        if let Some((id, ctl)) = tracks.remove(key) {
            if !tracks.values().any(|(other, _)| *other == id) {
                ctl.cancel();
            }
        }
    }

    /// Everything running in the background: before a reload or re-open replaces the file.
    fn cancel_all(&self) {
        self.cancel_search();
        for (_, (_, ctl)) in self.tracks.lock().unwrap().drain() {
            ctl.cancel();
        }
    }
}

struct Loaded {
    session: Session,
    req: OpenRequest,
    db_path: PathBuf,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct OpenRequest {
    filelist: Option<String>,
    top: Option<String>,
    wave: Option<String>,
    /// Directory the Filelist's relative paths are resolved against.
    cwd: String,
    /// User Scope Binding Rules (from `-vtop <file>` or a Session).
    #[serde(default)]
    rules: Vec<ScopeBindingRule>,
    /// A Session file to restore (`-session <file>`); its content, for the UI.
    #[serde(default)]
    session: Option<serde_json::Value>,
    /// A signal list to restore (`-rc <file>`), in full.
    #[serde(default)]
    signals: Option<String>,
}

#[derive(Serialize)]
struct OpenInfo {
    root: i64,
    end_time: u64,
    timescale_fs: u64,
    wave: Option<String>,
    stale_files: Vec<String>,
    errors: usize,
    warnings: usize,
    auto_rules: Vec<ScopeBindingRule>,
}

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Scope Binding Rules file: one `wave_scope design_scope` pair per line; `#` starts a comment.
fn read_rules(path: &Path) -> Result<Vec<ScopeBindingRule>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut rules = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        let [wave_scope, design_scope] = parts[..] else {
            return Err(format!("{}:{}: expected `wave_scope design_scope`", path.display(), n + 1));
        };
        rules.push(ScopeBindingRule { wave_scope: wave_scope.into(), design_scope: design_scope.into() });
    }
    Ok(rules)
}

const USAGE: &str = "\
muzio: a SystemVerilog RTL and waveform debugger

Usage:
  muzio                                       start, then File > Open...
  muzio -f <filelist> -top <module> [-wave <file>] [options]
  muzio -session <file.muzio>

Options:
  -f <filelist>        the design's files, +incdir+, +define+ (as for a simulator);
                       its paths are relative to the current directory
  -top <module>        the Top to elaborate (also --top)
  -wave <file>         VCD or FST waveform (also --wave, -ssf); can be loaded later
  -rc <file>           waveform signals to restore, saved with File > Save signals...
                       (also -sswr)
  -vtop <map>          Scope Binding Rules, one `wave_scope design_scope` per line
  -session <file>      reopen a saved Session
  -h, --help           print this and exit (also -help)
  -V, --version        print the version and exit

Environment:
  MUZIO_EDITOR         command for Open in editor, with {file} and {line},
                       unless one is chosen in muzio
  MUZIO_INDEX          the indexer to run (default: muzio-index beside muzio)

Example:
  muzio -f run.f -top tb_top -wave sim.fst -rc signal.rc
";

/// The command line (see [`USAGE`]).
fn parse_args() -> Option<OpenRequest> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut req = OpenRequest { cwd: std::env::current_dir().ok()?.display().to_string(), ..Default::default() };
    let mut i = 0;
    while i < args.len() {
        let val = args.get(i + 1).cloned();
        match args[i].as_str() {
            "-f" => req.filelist = val,
            "-top" | "--top" => req.top = val,
            "-wave" | "--wave" | "-ssf" => req.wave = val,
            "-rc" | "--rc" | "-sswr" => req.signals = val.map(|v| Path::new(&req.cwd).join(v).display().to_string()),
            "-vtop" => match val.as_deref().map(|v| read_rules(&Path::new(&req.cwd).join(v))) {
                Some(Ok(rules)) => req.rules.extend(rules),
                Some(Err(e)) => eprintln!("muzio: {e}"),
                None => {}
            },
            "-session" => {
                let path = Path::new(&req.cwd).join(val.as_deref().unwrap_or_default());
                match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| {
                    serde_json::from_str::<serde_json::Value>(&t).map_err(|e| e.to_string())
                }) {
                    Ok(v) => {
                        // The Session's own open request, resolved relative to the Session file.
                        if let Ok(mut r) = serde_json::from_value::<OpenRequest>(v["open"].clone()) {
                            let base = path.parent().unwrap_or(Path::new("."));
                            r.cwd = base.join(&r.cwd).display().to_string();
                            r.session = Some(v);
                            return Some(r);
                        }
                        eprintln!("muzio: {}: not a Session file", path.display());
                    }
                    Err(e) => eprintln!("muzio: {}: {e}", path.display()),
                }
            }
            other => {
                eprintln!("muzio: ignored: {other} (see muzio --help)");
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    (req.filelist.is_some() || req.wave.is_some()).then_some(req)
}

fn indexer() -> PathBuf {
    if let Ok(p) = std::env::var("MUZIO_INDEX") {
        return p.into();
    }
    if let Some(p) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("muzio-index"))) {
        if p.exists() {
            return p;
        }
    }
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/indexer/muzio-index"))
}

fn cache_path(req: &OpenRequest) -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    // A rebuilt indexer may write a different database for the same inputs.
    let indexer_stamp = std::fs::metadata(indexer())
        .and_then(|m| m.modified())
        .map(|t| format!("{t:?}"))
        .unwrap_or_default();
    let key = format!(
        "{}\0{}\0{}\0{indexer_stamp}",
        req.cwd,
        req.filelist.as_deref().unwrap_or(""),
        req.top.as_deref().unwrap_or("")
    );
    let mut h: u64 = 1469598103934665603;
    for b in key.bytes() {
        h = (h ^ b as u64).wrapping_mul(1099511628211);
    }
    PathBuf::from(home).join(".cache/muzio").join(format!("{h:016x}.db"))
}

fn run_indexer(req: &OpenRequest, out: &Path) -> CmdResult<()> {
    std::fs::create_dir_all(out.parent().unwrap()).map_err(err)?;
    let mut cmd = Command::new(indexer());
    cmd.current_dir(&req.cwd);
    if let Some(f) = &req.filelist {
        cmd.args(["-f", f]);
    }
    if let Some(t) = &req.top {
        cmd.args(["--top", t]);
    }
    let o = cmd.arg("-o").arg(out).output().map_err(|e| format!("cannot run muzio-index: {e}"))?;
    if !o.status.success() {
        return Err(format!("muzio-index failed:\n{}", String::from_utf8_lossy(&o.stderr)));
    }
    Ok(())
}

/// Source files changed since the Design Database was built, and Filelists written after it.
fn stale_files(l: &Loaded) -> Vec<String> {
    let mut out = l.session.db.stale_files();
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    if let (Some(f), Some(built)) = (&l.req.filelist, modified(&l.db_path)) {
        let cwd = Path::new(&l.req.cwd);
        let (mut sources, mut lists) = (Vec::new(), Vec::new());
        filelist_sources(cwd, &cwd.join(f), &mut sources, &mut lists, 0);
        out.extend(lists.iter().filter(|p| modified(p).is_some_and(|t| t > built)).map(|p| p.display().to_string()));
    }
    out
}

fn open_info(l: &Loaded) -> OpenInfo {
    let s = &l.session;
    let d = s.db.diagnostics();
    OpenInfo {
        root: s.db.virtual_top().id,
        end_time: s.end_time(),
        timescale_fs: s.timescale_fs(),
        wave: l.req.wave.clone(),
        stale_files: stale_files(l),
        errors: d.iter().filter(|d| d.severity == "error" || d.severity == "fatal").count(),
        warnings: d.iter().filter(|d| d.severity == "warning").count(),
        auto_rules: s.binding.auto_rules().to_vec(),
    }
}

fn load(req: OpenRequest, force_index: bool) -> CmdResult<Loaded> {
    let db_path = cache_path(&req);
    if force_index || !db_path.exists() {
        // Written beside, then put in place: an indexer that fails leaves the database there was.
        let new = db_path.with_extension("new");
        run_indexer(&req, &new)?;
        std::fs::rename(&new, &db_path).map_err(err)?;
    }
    let wave = req.wave.as_ref().map(|w| Path::new(&req.cwd).join(w));
    let session = Session::open(&db_path, wave.as_deref(), req.rules.clone()).map_err(err)?;
    Ok(Loaded { session, req, db_path })
}

fn with<T>(app: &State<App>, f: impl FnOnce(&mut Loaded) -> CmdResult<T>) -> CmdResult<T> {
    let mut g = app.session.lock().unwrap();
    f(g.as_mut().ok_or("nothing is open")?)
}

#[tauri::command]
fn startup_args() -> Option<OpenRequest> {
    parse_args()
}

#[tauri::command]
fn open_design(app: State<App>, req: OpenRequest) -> CmdResult<OpenInfo> {
    app.cancel_all();
    let loaded = load(req, false)?;
    let info = open_info(&loaded);
    *app.session.lock().unwrap() = Some(loaded);
    Ok(info)
}

#[derive(Serialize)]
struct Reloaded {
    info: OpenInfo,
    /// The design was indexed again: ids of scopes and Signals are new.
    reindexed: bool,
    /// Why the design could not be indexed again (the one there was stays).
    rtl_error: Option<String>,
}

/// Reloads what changed on disk: the design, indexed again when its sources changed (or
/// `force`), and the Waveform File.
// Off the main thread: indexing a large design takes a while.
#[tauri::command(async)]
fn reload(app: State<App>, force: bool) -> CmdResult<Reloaded> {
    let req = with(&app, |l| Ok((force || !stale_files(l).is_empty()).then(|| l.req.clone())))?;
    let mut rtl_error = None;
    if let Some(req) = req {
        match load(req, true) {
            Ok(loaded) => {
                app.cancel_all();
                let info = open_info(&loaded);
                *app.session.lock().unwrap() = Some(loaded);
                return Ok(Reloaded { info, reindexed: true, rtl_error });
            }
            Err(e) => rtl_error = Some(e),
        }
    }
    app.cancel_all();
    with(&app, |l| {
        let wave = l.req.wave.as_ref().map(|w| Path::new(&l.req.cwd).join(w));
        l.session = Session::open(&l.db_path, wave.as_deref(), l.session.rules.clone()).map_err(err)?;
        Ok(Reloaded { info: open_info(l), reindexed: false, rtl_error })
    })
}

/// Reads a signal list (`path` absolute, or relative to the working directory).
#[tauri::command]
fn signals_read(app: State<App>, path: String) -> CmdResult<String> {
    let full = with(&app, |l| Ok(Path::new(&l.req.cwd).join(&path)))?;
    std::fs::read_to_string(&full).map_err(|e| format!("{}: {e}", full.display()))
}

/// Writes a signal list.
#[tauri::command]
fn signals_write(app: State<App>, path: String, text: String) -> CmdResult<()> {
    let full = with(&app, |l| Ok(Path::new(&l.req.cwd).join(&path)))?;
    std::fs::write(&full, text).map_err(|e| format!("{}: {e}", full.display()))
}

/// Writes a text file at an absolute path (the Messages saved), open design or not.
#[tauri::command]
fn text_write(path: String, text: String) -> CmdResult<()> {
    std::fs::write(&path, text).map_err(|e| format!("{path}: {e}"))
}

/// Loads a Waveform File into the open design, keeping its Design Database (nothing is indexed
/// again): `path` is absolute or relative to the working directory. On an error the open
/// waveform, if any, stays.
#[tauri::command]
fn load_wave(app: State<App>, path: String) -> CmdResult<OpenInfo> {
    // A file that is not there changes nothing, not even the reads in progress.
    let full = with(&app, |l| Ok(Path::new(&l.req.cwd).join(&path)))?;
    if !full.is_file() {
        return Err(format!("no such Waveform File: {}", full.display()));
    }
    app.cancel_all();
    with(&app, |l| {
        l.session = Session::open(&l.db_path, Some(&full), l.session.rules.clone()).map_err(err)?;
        l.req.wave = Some(path);
        Ok(open_info(l))
    })
}

/// Size and modification time of the Waveform File, to notice a re-run of the simulation.
#[tauri::command]
fn wave_stamp(app: State<App>) -> CmdResult<Option<(u64, String)>> {
    with(&app, |l| {
        let Some(w) = &l.req.wave else { return Ok(None) };
        let m = std::fs::metadata(Path::new(&l.req.cwd).join(w)).map_err(err)?;
        Ok(Some((m.len(), format!("{:?}", m.modified().map_err(err)?))))
    })
}

#[tauri::command]
fn binding_rules(app: State<App>) -> CmdResult<(Vec<ScopeBindingRule>, Vec<ScopeBindingRule>)> {
    with(&app, |l| Ok((l.session.binding.auto_rules().to_vec(), l.session.rules.clone())))
}

#[derive(serde::Serialize)]
struct BindingHints {
    /// Outermost scopes of the Waveform File.
    wave_tops: Vec<String>,
    wave_scopes: Vec<String>,
    design_scopes: Vec<String>,
}

/// Scope names to offer in the Scope Binding Rules dialog.
#[tauri::command]
fn binding_hints(app: State<App>) -> CmdResult<BindingHints> {
    with(&app, |l| {
        let wave_scopes = l.session.wave.as_ref().map(|w| w.scope_paths()).unwrap_or_default();
        let wave_tops = wave_scopes.iter().filter(|s| !s.contains('.')).cloned().collect();
        let design_scopes = l.session.db.scope_paths().into_iter().map(str::to_string).collect();
        Ok(BindingHints { wave_tops, wave_scopes, design_scopes })
    })
}

/// Replaces the user Scope Binding Rules and rebinds.
#[tauri::command]
fn set_binding_rules(app: State<App>, rules: Vec<ScopeBindingRule>) -> CmdResult<usize> {
    with(&app, |l| {
        l.session.rules = rules.clone();
        l.req.rules = rules;
        l.session.rebind();
        let s = &l.session;
        Ok(s.db.signals().filter(|g| s.binding.wave_path(g.id).is_some()).count())
    })
}

#[tauri::command]
fn load_rules_file(path: String) -> CmdResult<Vec<ScopeBindingRule>> {
    read_rules(Path::new(&path))
}

#[tauri::command]
fn signal_by_path(app: State<App>, path: String) -> CmdResult<Option<i64>> {
    with(&app, |l| Ok(l.session.db.signal_by_path(&path).map(|g| g.id)))
}

/// Signals by path, `None` for paths not in the design (elements of large arrays are made here).
#[tauri::command]
fn signals_by_path(app: State<App>, paths: Vec<String>) -> CmdResult<Vec<Option<i64>>> {
    with(&app, |l| Ok(paths.iter().map(|p| l.session.db.signal_by_path(p).map(|g| g.id)).collect()))
}

/// Writes a Session file. `state` is the UI's state; the open request is added here, with the
/// working directory made relative to the Session file when possible.
#[tauri::command]
fn save_session(app: State<App>, path: String, state: serde_json::Value) -> CmdResult<()> {
    with(&app, |l| {
        let target = Path::new(&l.req.cwd).join(&path);
        let mut open = l.req.clone();
        open.session = None;
        open.signals = None;
        if let (Some(dir), Ok(cwd)) = (target.parent(), Path::new(&l.req.cwd).canonicalize()) {
            if let Ok(dir) = dir.canonicalize() {
                if let Ok(rel) = cwd.strip_prefix(&dir) {
                    open.cwd = if rel.as_os_str().is_empty() { ".".into() } else { rel.display().to_string() };
                }
            }
        }
        let doc = serde_json::json!({ "version": 1, "open": open, "ui": state });
        std::fs::write(&target, serde_json::to_string_pretty(&doc).map_err(err)?).map_err(err)?;
        Ok(())
    })
}

#[tauri::command]
fn children(app: State<App>, scope: i64) -> CmdResult<Children> {
    with(&app, |l| l.session.children(scope).map_err(err))
}

#[derive(Serialize)]
struct SourceView {
    #[serde(flatten)]
    src: ScopeSource,
    text: Option<String>,
}

#[tauri::command]
/// `at_instantiation`: an Instance's source where it is instantiated, not its Module's.
fn scope_source(app: State<App>, scope: i64, at_instantiation: Option<bool>) -> CmdResult<SourceView> {
    with(&app, |l| {
        let src = if at_instantiation == Some(true) { l.session.instantiation_source(scope) } else { l.session.scope_source(scope) };
        let src = src.map_err(err)?;
        let text = src.file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        Ok(SourceView { src, text })
    })
}

/// Text of a design source file (e.g. class code reached by a Virtual Interface trace hit).
#[tauri::command]
fn file_source(app: State<App>, file: String) -> CmdResult<String> {
    with(&app, |l| {
        if !l.session.db.has_file(&file) {
            return Err(format!("{file} is not a source file of the design"));
        }
        std::fs::read_to_string(&file).map_err(err)
    })
}

/// The `include directives and the inactive text of a source file.
#[tauri::command]
fn source_marks(app: State<App>, file: String) -> CmdResult<muzio_core::design::SourceMarks> {
    with(&app, |l| Ok(l.session.db.source_marks(&file)))
}

#[tauri::command]
fn annotations(app: State<App>, scope: i64, time: u64, radix: Radix) -> CmdResult<Vec<Annotation>> {
    with(&app, |l| Ok(l.session.annotations(scope, time, radix)))
}

#[derive(Serialize)]
struct TracksStarted {
    /// The job reading the rows not answered at once.
    id: u64,
    /// By row: the Track answered at once, or `None` for one the job reads.
    data: Vec<Option<TrackData>>,
}

#[derive(Clone, Serialize)]
struct TrackDone {
    id: u64,
    key: String,
    data: Option<TrackData>,
    cancelled: bool,
}

#[derive(Deserialize)]
struct TrackRow {
    key: String,
    signal: i64,
    fields: bool,
    /// Some of the signal's bits instead of all.
    slice: Option<muzio_core::session::Slice>,
}

/// Fetches the Tracks (and struct fields) of waveform rows for `view`. Rows whose signal must be
/// read from the Waveform File are read together by one job on its own threads, without holding
/// the Session; each ends with a `track-done` event. `key` names a row: a newer fetch for it
/// replaces the older one.
#[tauri::command]
fn fetch_tracks(app: State<App>, handle: AppHandle, rows: Vec<TrackRow>, radix: Radix, view: View) -> CmdResult<TracksStarted> {
    for r in &rows {
        app.cancel_track(&r.key);
    }
    let id = app.next_search.fetch_add(1, Ordering::Relaxed) + 1;
    let req: Vec<_> = rows.iter().map(|r| muzio_core::session::RowRequest { signal: r.signal, fields: r.fields, slice: r.slice }).collect();
    let (data, job) = with(&app, |l| l.session.fetch_rows(&req, radix, view).map_err(err))?;
    let Some(job) = job else { return Ok(TracksStarted { id, data }) };
    let ctl = Arc::new(Control::default());
    let keys: Vec<String> = job.slots().map(|i| rows[i].key.clone()).collect();
    {
        let mut tracks = app.tracks.lock().unwrap();
        for k in &keys {
            tracks.insert(k.clone(), (id, ctl.clone()));
        }
    }
    std::thread::spawn(move || {
        let res = job.run(&ctl);
        let state = handle.state::<App>();
        let mut tracks = state.tracks.lock().unwrap();
        for k in &keys {
            if tracks.get(k).is_some_and(|(cur, _)| *cur == id) {
                tracks.remove(k);
            }
        }
        drop(tracks);
        // Rows go out together, a few hundred to an event: one event per row costs more than
        // the rows of a large batch take to draw.
        let all: Vec<TrackDone> = match res {
            Ok(done) => done.into_iter().map(|(slot, d)| TrackDone { id, key: rows[slot].key.clone(), data: Some(d), cancelled: false }).collect(),
            Err(_) => keys.into_iter().map(|key| TrackDone { id, key, data: None, cancelled: true }).collect(),
        };
        for chunk in all.chunks(256) {
            let _ = handle.emit("track-done", chunk);
        }
    });
    Ok(TracksStarted { id, data })
}

#[tauri::command]
fn cancel_track(app: State<App>, key: String) {
    app.cancel_track(&key);
}

/// Rows whose Track is being read, with the share done (0 to 1).
#[tauri::command]
fn track_progress(app: State<App>) -> Vec<(String, f64)> {
    app.tracks.lock().unwrap().iter().map(|(k, (_, ctl))| (k.clone(), ctl.progress())).collect()
}

#[tauri::command]
fn values_at(app: State<App>, signals: Vec<i64>, slices: Option<Vec<Option<muzio_core::session::Slice>>>, time: u64, radix: Radix) -> CmdResult<Vec<Option<String>>> {
    let slices = slices.unwrap_or_default();
    let rows: Vec<_> = signals.iter().enumerate().map(|(i, s)| (*s, slices.get(i).copied().flatten())).collect();
    with(&app, |l| Ok(l.session.values_of(&rows, time, radix)))
}

#[derive(Serialize)]
struct SearchStarted {
    id: u64,
    /// Answered at once: `time` is the result.
    done: bool,
    time: Option<u64>,
}

#[derive(Clone, Serialize)]
struct SearchDone {
    id: u64,
    time: Option<u64>,
    cancelled: bool,
}

/// Starts an edge or value search. One that needs to read the Waveform File runs on its own
/// thread, without holding the Session, and ends with a `search-done` event.
#[tauri::command]
fn start_search(app: State<App>, handle: AppHandle, signal: i64, time: u64, query: Query) -> CmdResult<SearchStarted> {
    app.cancel_search();
    let id = app.next_search.fetch_add(1, Ordering::Relaxed) + 1;
    let job = match with(&app, |l| Ok(l.session.search(signal, time, query)))? {
        Search::Done(time) => return Ok(SearchStarted { id, done: true, time }),
        Search::Job(job) => job,
    };
    let ctl = Arc::new(Control::default());
    *app.search.lock().unwrap() = Some((id, ctl.clone()));
    std::thread::spawn(move || {
        let res = job.run(&ctl);
        let state = handle.state::<App>();
        let mut current = state.search.lock().unwrap();
        if current.as_ref().is_some_and(|(cur, _)| *cur == id) {
            *current = None;
        }
        drop(current);
        let done = SearchDone { id, time: res.unwrap_or(None), cancelled: res.is_err() };
        let _ = handle.emit("search-done", done);
    });
    Ok(SearchStarted { id, done: false, time: None })
}

#[tauri::command]
fn cancel_search(app: State<App>) {
    app.cancel_search();
}

/// Id and share done (0 to 1) of the running search.
#[tauri::command]
fn search_progress(app: State<App>) -> Option<(u64, f64)> {
    app.search.lock().unwrap().as_ref().map(|(id, ctl)| (*id, ctl.progress()))
}

#[tauri::command]
fn signal_row(app: State<App>, signal: i64) -> CmdResult<Option<muzio_core::session::SignalRow>> {
    with(&app, |l| Ok(l.session.signal_row(signal)))
}

/// [`signal_row`] of many signals in one call.
#[tauri::command]
fn signal_rows(app: State<App>, signals: Vec<i64>) -> CmdResult<Vec<Option<muzio_core::session::SignalRow>>> {
    with(&app, |l| Ok(signals.iter().map(|s| l.session.signal_row(*s)).collect()))
}

#[tauri::command]
fn signal_target(app: State<App>, signal: i64) -> CmdResult<Option<SignalTarget>> {
    with(&app, |l| Ok(l.session.signal_target(signal)))
}

#[tauri::command]
fn wave_target(app: State<App>, wave_path: String) -> CmdResult<Option<SignalTarget>> {
    with(&app, |l| Ok(l.session.target_of_wave_path(&wave_path)))
}

#[derive(Serialize)]
struct TraceView {
    #[serde(flatten)]
    hit: muzio_core::trace::TraceHit,
    /// The source line of the site, trimmed.
    text: String,
    scope_path: String,
}

#[tauri::command]
fn trace(app: State<App>, signal: i64, role: muzio_core::trace::Role) -> CmdResult<Vec<TraceView>> {
    with(&app, |l| {
        let db = &l.session.db;
        let mut files: std::collections::HashMap<String, Vec<String>> = Default::default();
        Ok(muzio_core::trace::trace(db, signal, role)
            .into_iter()
            .map(|hit| {
                let lines = files.entry(hit.loc.file.clone()).or_insert_with(|| {
                    std::fs::read_to_string(&hit.loc.file).unwrap_or_default().lines().map(str::to_string).collect()
                });
                let text = lines.get(hit.loc.line as usize - 1).map(|t| t.trim().to_string()).unwrap_or_default();
                let scope_path = l.session.signal_target(hit.signal).map(|t| t.scope_path).unwrap_or_default();
                TraceView { hit, text, scope_path }
            })
            .collect())
    })
}

#[derive(Serialize)]
struct ActiveCandidate {
    #[serde(flatten)]
    c: muzio_core::active::Candidate,
    /// The source line of the assignment, trimmed.
    text: String,
    scope_path: String,
    /// The right-hand side's value as shown in `radix`.
    rhs_text: Option<String>,
}

#[derive(Serialize)]
struct ActiveView {
    time: Option<u64>,
    /// The value the Signal changed to, as shown in `radix`.
    value: Option<String>,
    path: String,
    candidates: Vec<ActiveCandidate>,
}

/// Which driver of `signal` made its value at `time`: its last change at or before `time`, and
/// its drivers, those whose right-hand side gives the new value first.
#[tauri::command]
fn active_driver(app: State<App>, signal: i64, time: u64, radix: Radix) -> CmdResult<ActiveView> {
    with(&app, |l| {
        let a = l.session.active_driver(signal, time);
        let alias = l.session.alias(signal);
        let db = &l.session.db;
        let g = db.signal(signal).ok_or("no such signal")?;
        let show = |b: &str| muzio_core::value::format_as(b, radix, db, g.type_id, alias.as_deref());
        let mut files: std::collections::HashMap<String, Vec<String>> = Default::default();
        let candidates = a
            .candidates
            .into_iter()
            .map(|c| {
                let lines = files.entry(c.hit.loc.file.clone()).or_insert_with(|| {
                    std::fs::read_to_string(&c.hit.loc.file).unwrap_or_default().lines().map(str::to_string).collect()
                });
                let text = lines.get(c.hit.loc.line as usize - 1).map(|t| t.trim().to_string()).unwrap_or_default();
                let scope_path = l.session.signal_target(c.hit.signal).map(|t| t.scope_path).unwrap_or_default();
                let rhs_text = c.rhs_bits.as_deref().map(show);
                ActiveCandidate { c, text, scope_path, rhs_text }
            })
            .collect();
        Ok(ActiveView { time: a.time, value: a.bits.as_deref().map(show), path: g.path.clone(), candidates })
    })
}

#[derive(Serialize)]
struct AliasView {
    path: String,
    width: u32,
    /// The names shown now, by value.
    names: Vec<(u64, String)>,
    /// What the source offers.
    source: Vec<(u64, String)>,
}

/// A signal's alias, and what its source offers for one.
#[tauri::command]
fn alias_get(app: State<App>, signal: i64) -> CmdResult<AliasView> {
    with(&app, |l| {
        let g = l.session.db.signal(signal).ok_or("no such signal")?;
        let (path, width) = (g.path.clone(), g.width);
        Ok(AliasView { path, width, names: l.session.alias_list(signal), source: l.session.alias_from_source(signal) })
    })
}

/// Sets the alias of `signals`; an empty list removes it.
#[tauri::command]
fn alias_set(app: State<App>, signals: Vec<i64>, names: Vec<(u64, String)>) -> CmdResult<()> {
    with(&app, |l| {
        for s in signals {
            l.session.set_alias(s, names.clone());
        }
        Ok(())
    })
}

/// Reads alias text: `value name` lines (see [`muzio_core::alias::parse`]).
#[tauri::command]
fn alias_parse(text: String) -> CmdResult<Vec<(u64, String)>> {
    muzio_core::alias::parse(&text).map_err(err)
}

/// Reads an alias file.
#[tauri::command]
fn alias_read_file(path: String) -> CmdResult<Vec<(u64, String)>> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    muzio_core::alias::parse(&text).map_err(|e| format!("{path}: {e}"))
}

/// Writes an alias file, one `value name` per line.
#[tauri::command]
fn alias_write_file(path: String, names: Vec<(u64, String)>) -> CmdResult<()> {
    let mut text = String::from("# muzio alias file: value name\n");
    for (v, n) in names {
        text += &format!("{v} {n}\n");
    }
    std::fs::write(&path, text).map_err(|e| format!("{path}: {e}"))
}

/// Puts `text` on the system clipboard.
#[tauri::command]
// Async: off the main thread, so a slow clipboard (an X server under load) holds nothing up.
async fn copy_text(app: State<'_, App>, text: String) -> CmdResult<()> {
    let mut c = app.clipboard.lock().unwrap();
    if c.is_none() {
        *c = Some(arboard::Clipboard::new().map_err(err)?);
    }
    c.as_mut().unwrap().set_text(text).map_err(err)
}

/// A scope found by name, or an Instance of a Module.
#[derive(Serialize)]
struct ScopeHit {
    id: i64,
    path: String,
    kind: String,
    def_name: Option<String>,
    /// Where it is: for an Instance, where it is instantiated (in its parent's source).
    loc: Option<muzio_core::design::Loc>,
    /// The scope it is in, and that scope's path.
    parent: Option<i64>,
    parent_path: Option<String>,
}

#[derive(Serialize)]
struct SignalHit {
    id: i64,
    path: String,
    kind: String,
    direction: Option<String>,
    ty: String,
}

#[derive(Serialize)]
struct FoundView {
    scopes: Vec<ScopeHit>,
    signals: Vec<SignalHit>,
    scope_count: usize,
    signal_count: usize,
}

fn scope_hit(db: &muzio_core::DesignDb, s: &muzio_core::design::Scope) -> ScopeHit {
    ScopeHit {
        id: s.id,
        path: s.path.clone(),
        kind: s.kind.clone(),
        def_name: s.def_name.clone(),
        loc: s.loc.clone(),
        parent: s.parent,
        parent_path: s.parent.and_then(|p| db.scope(p)).map(|p| p.path.clone()),
    }
}

/// Instances, generate blocks, packages and Signals of the whole design whose name matches
/// `query` (text anywhere; `*` `?` for the whole name; with a `.`, on the path).
#[tauri::command]
fn find_names(app: State<App>, query: String, limit: usize) -> CmdResult<FoundView> {
    with(&app, |l| {
        let db = &l.session.db;
        let f = db.find(&query, limit);
        Ok(FoundView {
            scopes: f.scopes.iter().map(|s| scope_hit(db, s)).collect(),
            signals: f
                .signals
                .iter()
                .map(|g| SignalHit { id: g.id, path: g.path.clone(), kind: g.kind.clone(), direction: g.direction.clone(), ty: g.ty.clone() })
                .collect(),
            scope_count: f.scope_count,
            signal_count: f.signal_count,
        })
    })
}

/// The Instances of a Module (interface, program), with where each is instantiated.
#[tauri::command]
fn instances_of(app: State<App>, module: String) -> CmdResult<Vec<ScopeHit>> {
    with(&app, |l| Ok(l.session.db.instances_of(&module).into_iter().map(|s| scope_hit(&l.session.db, s)).collect()))
}

/// The names of the Modules, interfaces and programs instantiated in the design.
#[tauri::command]
fn module_names(app: State<App>) -> CmdResult<Vec<String>> {
    with(&app, |l| Ok(l.session.db.definitions().into_keys().map(String::from).collect()))
}

#[tauri::command]
fn diagnostics(app: State<App>) -> CmdResult<Vec<muzio_core::design::Diagnostic>> {
    with(&app, |l| Ok(l.session.db.diagnostics().to_vec()))
}

/// Editors known, by name: the command, with `{file}` and `{line}`. Those that run in a terminal
/// get one.
const EDITORS: &[(&str, &str)] = &[
    ("VS Code", "code -g {file}:{line}"),
    ("GVim", "gvim +{line} {file}"),
    ("Vim (in a terminal)", "x-terminal-emulator -e vim +{line} {file}"),
    ("Neovim (in a terminal)", "x-terminal-emulator -e nvim +{line} {file}"),
    ("Emacs", "emacs +{line} {file}"),
    ("gedit", "gedit {file} +{line}"),
    ("Xed", "xed +{line} {file}"),
    ("Kate", "kate -l {line} {file}"),
    ("NEdit", "nedit +{line} {file}"),
    ("Sublime Text", "subl {file}:{line}"),
    ("Nano (in a terminal)", "x-terminal-emulator -e nano +{line} {file}"),
];

fn on_path(cmd: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

#[derive(Serialize)]
struct Editors {
    /// The installed ones: name and command.
    installed: Vec<(&'static str, &'static str)>,
    /// The command used when none is chosen.
    default: String,
}

fn editors() -> Editors {
    let words = |c: &str| c.split_whitespace().filter(|w| !w.starts_with(['-', '+', '{'])).map(str::to_string).collect::<Vec<_>>();
    let installed: Vec<_> = EDITORS.iter().copied().filter(|(_, c)| words(c).iter().all(|w| on_path(w))).collect();
    let first = installed.first().map_or(EDITORS[0].1, |e| e.1);
    let default = std::env::var("MUZIO_EDITOR").ok().filter(|e| !e.trim().is_empty()).unwrap_or_else(|| first.into());
    Editors { installed, default }
}

#[tauri::command]
fn editor_list() -> Editors {
    editors()
}

/// Opens a file in the user's editor: `editor`, a command with `{file}` and `{line}`; without
/// one `MUZIO_EDITOR`, or the first editor installed.
#[tauri::command]
fn open_external(file: String, line: u32, editor: Option<String>) -> CmdResult<()> {
    let tpl = editor.filter(|e| !e.trim().is_empty()).unwrap_or_else(|| editors().default);
    let parts: Vec<String> = tpl
        .split_whitespace()
        .map(|p| p.replace("{file}", &file).replace("{line}", &line.to_string()))
        .collect();
    let (cmd, args) = parts.split_first().ok_or("the editor's command is empty")?;
    let mut child = Command::new(cmd).args(args).spawn().map_err(|e| format!("cannot run {cmd}: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[derive(Deserialize)]
struct PickFilter {
    name: String,
    extensions: Vec<String>,
}

/// A native chooser: `kind` is `file`, `dir` or `save`. `None` when the user cancels.
#[tauri::command]
async fn pick_path(
    app: AppHandle,
    kind: String,
    title: String,
    dir: Option<String>,
    name: Option<String>,
    filters: Vec<PickFilter>,
) -> CmdResult<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app.dialog().file().set_title(&title);
    if let Some(dir) = dir.filter(|d| Path::new(d).is_dir()) {
        d = d.set_directory(dir);
    }
    if let Some(n) = name {
        d = d.set_file_name(n);
    }
    for f in &filters {
        let exts: Vec<&str> = f.extensions.iter().map(String::as_str).collect();
        d = d.add_filter(&f.name, &exts);
    }
    let picked = match kind.as_str() {
        "dir" => d.blocking_pick_folder(),
        "save" => d.blocking_save_file(),
        _ => d.blocking_pick_file(),
    };
    picked.map(|p| p.into_path().map(|p| p.display().to_string()).map_err(err)).transpose()
}

/// Source files a Filelist names, following nested `-f` (relative to `cwd`) and `-F` (relative
/// to the Filelist), and `-v` library files. Options and `+incdir+`-style arguments are skipped.
/// The Filelists read go to `lists`.
fn filelist_sources(cwd: &Path, filelist: &Path, out: &mut Vec<PathBuf>, lists: &mut Vec<PathBuf>, depth: u32) {
    let Ok(text) = std::fs::read_to_string(filelist) else { return };
    lists.push(filelist.to_path_buf());
    let here = filelist.parent().unwrap_or(cwd).to_path_buf();
    let mut words = text
        .lines()
        .map(|l| l.split("//").next().unwrap_or("").split('#').next().unwrap_or(""))
        .flat_map(str::split_whitespace)
        .map(str::to_string);
    while let Some(w) = words.next() {
        match w.as_str() {
            "-f" | "-F" => {
                if let Some(f) = words.next() {
                    let base = if w == "-F" { &here } else { cwd };
                    if depth < 8 {
                        filelist_sources(cwd, &base.join(f), out, lists, depth + 1);
                    }
                }
            }
            "-v" => out.extend(words.next().map(|f| cwd.join(f))),
            "-y" | "-top" | "--top" | "-o" => {
                words.next();
            }
            _ if w.starts_with('-') || w.starts_with('+') => {}
            _ => out.push(cwd.join(&w)),
        }
    }
}

#[derive(Serialize)]
struct FilelistModules {
    /// Declared but named nowhere else: likely Tops.
    tops: Vec<String>,
    others: Vec<String>,
}

/// Modules and programs the Filelist's files declare, sorted.
#[tauri::command]
fn filelist_modules(cwd: String, filelist: String) -> CmdResult<FilelistModules> {
    let cwd = PathBuf::from(cwd);
    let mut files = Vec::new();
    filelist_sources(&cwd, &cwd.join(&filelist), &mut files, &mut Vec::new(), 0);
    let mut declared = Vec::new();
    let mut uses: std::collections::HashMap<String, usize> = Default::default();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let mut prev = String::new();
        // The module being read: its own name inside it (`$dumpvars(0, tb)`, `endmodule : tb`)
        // is no use by another.
        let mut current: Option<String> = None;
        for tok in sv_tokens(&text) {
            if prev == "module" || prev == "program" {
                declared.push(tok.clone());
                current = Some(tok.clone());
            } else if matches!(tok.as_str(), "endmodule" | "endprogram") {
                current = None;
            } else if current.as_deref() != Some(tok.as_str()) && !(prev == ":" && current.is_none()) {
                *uses.entry(tok.clone()).or_default() += 1;
            }
            prev = tok;
        }
    }
    declared.sort();
    declared.dedup();
    let (tops, others) = declared.into_iter().partition(|m| uses.get(m).copied().unwrap_or(0) == 0);
    Ok(FilelistModules { tops, others })
}

/// Identifiers and `:` of SystemVerilog text, without comments and strings (enough to find
/// module names and where they are used).
fn sv_tokens(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
        } else if c == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' && b[i] != b'\n' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i += 1;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$') {
                i += 1;
            }
            out.push(text[s..i].to_string());
        } else if c.is_ascii_digit() || c == b'\'' || c == b'`' || c == b'$' {
            // Numbers, sized literals, macros and system tasks: not module names.
            i += 1;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$') {
                i += 1;
            }
        } else {
            if c == b':' {
                out.push(":".into());
            }
            i += 1;
        }
    }
    out
}

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[tauri::command]
fn app_version() -> &'static str {
    VERSION
}

/// What About shows: the version and how this program was built.
#[derive(Serialize)]
struct AboutInfo {
    version: &'static str,
    build_time: &'static str,
    commit: &'static str,
    target: String,
    profile: &'static str,
    tauri: &'static str,
    slang: &'static str,
    license: &'static str,
    homepage: &'static str,
}

#[tauri::command]
fn about_info() -> AboutInfo {
    AboutInfo {
        version: VERSION,
        build_time: env!("MUZIO_BUILD_TIME"),
        commit: env!("MUZIO_COMMIT"),
        target: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        profile: if cfg!(debug_assertions) { "debug" } else { "release" },
        tauri: tauri::VERSION,
        slang: env!("MUZIO_SLANG"),
        license: env!("CARGO_PKG_LICENSE"),
        homepage: "https://github.com/jychenjason/muzio",
    }
}

/// Settings file of a working directory: `muzio.rc`, one `key = value` per line, `#` comments.
const RC_NAME: &str = "muzio.rc";
const RC_HEADER: &str = "# muzio settings for this working directory: one `key = value` per line, # starts a comment.\n\
# muzio rewrites the values it changes and keeps everything else (comments, unknown keys).\n";

fn rc_path(dir: &str) -> PathBuf {
    let d = if dir.is_empty() { std::env::current_dir().unwrap_or_default() } else { PathBuf::from(dir) };
    d.join(RC_NAME)
}

/// `key = value` of a line, if it is one.
fn rc_entry(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    if t.starts_with('#') {
        return None;
    }
    let (k, v) = t.split_once('=')?;
    let k = k.trim();
    (!k.is_empty()).then(|| (k, v.trim()))
}

#[derive(Serialize)]
struct Rc {
    path: String,
    values: std::collections::BTreeMap<String, String>,
}

/// The settings of `dir` (empty when it has no muzio.rc).
#[tauri::command]
fn load_rc(dir: String) -> Rc {
    let path = rc_path(&dir);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let values = text.lines().filter_map(rc_entry).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    Rc { path: path.display().to_string(), values }
}

/// Sets values in `dir`'s muzio.rc (`None` removes the key), keeping its other lines. A file
/// left with no keys and only muzio's own header is removed.
#[tauri::command]
fn save_rc(dir: String, values: std::collections::BTreeMap<String, Option<String>>) -> CmdResult<String> {
    let path = rc_path(&dir);
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut todo = values.clone();
    let mut lines: Vec<String> = Vec::new();
    for line in old.lines() {
        match rc_entry(line).map(|(k, _)| k.to_string()) {
            Some(k) if todo.contains_key(&k) => {
                if let Some(Some(v)) = todo.remove(&k) {
                    lines.push(format!("{k} = {v}"));
                }
            }
            _ => lines.push(line.to_string()),
        }
    }
    for (k, v) in todo {
        if let Some(v) = v {
            lines.push(format!("{k} = {v}"));
        }
    }
    let mut text = lines.join("\n");
    if old.is_empty() {
        text = format!("{RC_HEADER}{text}");
    }
    let has_keys = text.lines().any(|l| rc_entry(l).is_some());
    let only_header = text.lines().all(|l| l.trim().is_empty() || RC_HEADER.lines().any(|h| h == l));
    if !has_keys && only_header {
        let _ = std::fs::remove_file(&path);
    } else {
        std::fs::write(&path, text + "\n").map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(path.display().to_string())
}

#[derive(Serialize)]
struct Fonts {
    monospace: Vec<String>,
    other: Vec<String>,
}

/// Font families installed (fontconfig), fixed-width ones apart.
#[tauri::command]
fn font_families() -> Fonts {
    let list = |pattern: &str| -> Vec<String> {
        let out = Command::new("fc-list").args([pattern, "family"]).output().map(|o| o.stdout).unwrap_or_default();
        let mut v: Vec<String> = String::from_utf8_lossy(&out)
            .lines()
            .filter_map(|l| l.split(',').next())
            .map(|f| f.trim().replace('\\', ""))
            .filter(|f| !f.is_empty())
            .collect();
        v.sort();
        v.dedup();
        v
    };
    let monospace = list(":spacing=mono");
    let other = list(":").into_iter().filter(|f| !monospace.contains(f)).collect();
    Fonts { monospace, other }
}

/// The UI test to run (`MUZIO_UI_TEST`: a test file, with `harness.js` beside it), as one script.
#[tauri::command]
fn ui_test_script() -> CmdResult<Option<String>> {
    let Some(path) = std::env::var_os("MUZIO_UI_TEST") else { return Ok(None) };
    let path = PathBuf::from(path);
    let harness = std::fs::read_to_string(path.with_file_name("harness.js")).map_err(err)?;
    let test = std::fs::read_to_string(&path).map_err(err)?;
    Ok(Some(format!(
        "(async () => {{\n{harness}\n{test}\nawait runTests();\n}})().catch((e) => \
         window.__TAURI__.core.invoke('ui_test_report', {{ passed: 0, failed: 1, log: ['harness: ' + (e?.stack || e)] }}));"
    )))
}

/// The end of a UI test: prints its log and exits, with status 1 if a test failed.
#[tauri::command]
fn ui_test_report(passed: u32, failed: u32, log: Vec<String>) {
    for l in &log {
        println!("{l}");
    }
    println!("{passed} passed, {failed} failed");
    std::process::exit(if failed > 0 { 1 } else { 0 });
}

/// Set when the UI has taken a close request (it asks the user); else the window closes on its own.
static CLOSE_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The UI has the close request: it asks the user whether to exit.
#[tauri::command]
fn close_prompt() {
    CLOSE_ASKED.store(true, Ordering::SeqCst);
}

/// Exits, as the user confirmed.
#[tauri::command]
fn exit_app(app: AppHandle) {
    app.exit(0);
}

fn main() {
    if std::env::args().skip(1).any(|a| matches!(a.as_str(), "--help" | "-help" | "-h")) {
        print!("{USAGE}");
        return;
    }
    if std::env::args().skip(1).any(|a| a == "--version" || a == "-V") {
        println!("muzio {VERSION}");
        return;
    }
    if std::env::var_os("MUZIO_UI_TEST").is_some() {
        // A UI test that never reports (a hung page) fails instead of running forever.
        let secs = std::env::var("MUZIO_UI_TEST_TIMEOUT").ok().and_then(|s| s.parse().ok()).unwrap_or(180);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(secs));
            eprintln!("UI test timed out after {secs} s");
            std::process::exit(2);
        });
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_title(&format!("muzio {VERSION}"));
                // The icon for the taskbar and window switcher: a small one, as panels draw the
                // window's icon at that size (the 512 px icon.png is for the installed launcher).
                if let Ok(icon) = tauri::image::Image::from_bytes(include_bytes!("../icons/64x64.png")) {
                    let _ = w.set_icon(icon);
                }
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            // The window's X: the UI asks first, as File > Exit. A UI that does not answer (hung)
            // does not keep the window open: it closes after 2 s.
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                CLOSE_ASKED.store(false, Ordering::SeqCst);
                let _ = w.emit("close-requested", ());
                let app = w.app_handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    if !CLOSE_ASKED.load(Ordering::SeqCst) {
                        app.exit(0);
                    }
                });
            }
        })
        .manage(App::default())
        .invoke_handler(tauri::generate_handler![
            startup_args,
            find_names,
            active_driver,
            alias_get,
            alias_set,
            alias_parse,
            alias_read_file,
            alias_write_file,
            copy_text,
            instances_of,
            module_names,
            open_design,
            reload,
            signals_read,
            signals_write,
            text_write,
            load_wave,
            children,
            scope_source,
            annotations,
            fetch_tracks,
            cancel_track,
            track_progress,
            values_at,
            start_search,
            cancel_search,
            search_progress,
            signal_row,
            signal_rows,
            signal_target,
            wave_target,
            diagnostics,
            trace,
            wave_stamp,
            file_source,
            binding_rules,
            binding_hints,
            set_binding_rules,
            load_rules_file,
            signal_by_path,
            signals_by_path,
            save_session,
            open_external,
            editor_list,
            source_marks,
            ui_test_script,
            pick_path,
            app_version,
            load_rc,
            save_rc,
            font_families,
            filelist_modules,
            ui_test_report,
            close_prompt,
            exit_app,
            about_info
        ])
        .run(tauri::generate_context!())
        .expect("error while running muzio");
}
