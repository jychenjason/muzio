// vl: Tauri shell over vl-core. Commands are thin wrappers around `Session`.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use tauri::State;
use vl_core::session::{Annotation, Children, ScopeSource, SignalTarget, Track, TrackChange, View};
use vl_core::value::Radix;
use vl_core::{ScopeBindingRule, Session};

#[derive(Default)]
struct App {
    session: Mutex<Option<Loaded>>,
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

/// `vl -f run.f -top tb_top -wave sim.fst` (also accepts `--top`, `-ssf`).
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
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    (req.filelist.is_some() || req.wave.is_some()).then_some(req)
}

fn indexer() -> PathBuf {
    if let Ok(p) = std::env::var("VL_INDEX") {
        return p.into();
    }
    if let Some(p) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("vl-index"))) {
        if p.exists() {
            return p;
        }
    }
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/indexer/vl-index"))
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
    PathBuf::from(home).join(".cache/vl").join(format!("{h:016x}.db"))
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
    let o = cmd.arg("-o").arg(out).output().map_err(|e| format!("cannot run vl-index: {e}"))?;
    if !o.status.success() {
        return Err(format!("vl-index failed:\n{}", String::from_utf8_lossy(&o.stderr)));
    }
    Ok(())
}

fn open_info(l: &Loaded) -> OpenInfo {
    let s = &l.session;
    let d = s.db.diagnostics();
    OpenInfo {
        root: s.db.virtual_top().id,
        end_time: s.end_time(),
        timescale_fs: s.timescale_fs(),
        wave: l.req.wave.clone(),
        stale_files: s.db.stale_files(),
        errors: d.iter().filter(|d| d.severity == "error" || d.severity == "fatal").count(),
        warnings: d.iter().filter(|d| d.severity == "warning").count(),
        auto_rules: s.binding.auto_rules().to_vec(),
    }
}

fn load(req: OpenRequest, force_index: bool) -> CmdResult<Loaded> {
    let db_path = cache_path(&req);
    if force_index || !db_path.exists() {
        run_indexer(&req, &db_path)?;
    }
    let wave = req.wave.as_ref().map(|w| Path::new(&req.cwd).join(w));
    let session = Session::open(&db_path, wave.as_deref(), vec![]).map_err(err)?;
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
    let loaded = load(req, false)?;
    let info = open_info(&loaded);
    *app.session.lock().unwrap() = Some(loaded);
    Ok(info)
}

#[tauri::command]
fn reindex(app: State<App>) -> CmdResult<OpenInfo> {
    let req = with(&app, |l| Ok(l.req.clone()))?;
    let loaded = load(req, true)?;
    let info = open_info(&loaded);
    *app.session.lock().unwrap() = Some(loaded);
    Ok(info)
}

/// Reloads the Waveform File after a rerun of the simulation, keeping the Design Database.
#[tauri::command]
fn reload_wave(app: State<App>) -> CmdResult<OpenInfo> {
    with(&app, |l| {
        let wave = l.req.wave.as_ref().map(|w| Path::new(&l.req.cwd).join(w));
        l.session = Session::open(&l.db_path, wave.as_deref(), l.session.rules.clone()).map_err(err)?;
        Ok(open_info(l))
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
fn scope_source(app: State<App>, scope: i64) -> CmdResult<SourceView> {
    with(&app, |l| {
        let src = l.session.scope_source(scope).map_err(err)?;
        let text = src.file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        Ok(SourceView { src, text })
    })
}

#[tauri::command]
fn annotations(app: State<App>, scope: i64, time: u64, radix: Radix) -> CmdResult<Vec<Annotation>> {
    with(&app, |l| Ok(l.session.annotations(scope, time, radix)))
}

#[tauri::command]
fn track(app: State<App>, signal: i64, radix: Radix, view: View) -> CmdResult<Track> {
    with(&app, |l| l.session.track(signal, radix, view).map_err(err))
}

#[tauri::command]
fn struct_tracks(app: State<App>, signal: i64, radix: Radix, view: View) -> CmdResult<Vec<(String, Vec<TrackChange>)>> {
    with(&app, |l| l.session.struct_tracks(signal, radix, view).map_err(err))
}

#[tauri::command]
fn values_at(app: State<App>, signals: Vec<i64>, time: u64, radix: Radix) -> CmdResult<Vec<Option<String>>> {
    with(&app, |l| Ok(l.session.values_at(&signals, time, radix)))
}

#[tauri::command]
fn next_change(app: State<App>, signal: i64, time: u64, forward: bool) -> CmdResult<Option<u64>> {
    with(&app, |l| Ok(l.session.next_change(signal, time, forward)))
}

#[tauri::command]
fn find_value(app: State<App>, signal: i64, time: u64, text: String, radix: Radix) -> CmdResult<Option<u64>> {
    with(&app, |l| Ok(l.session.find_value(signal, time, &text, radix)))
}

#[tauri::command]
fn signal_row(app: State<App>, signal: i64) -> CmdResult<Option<vl_core::session::SignalRow>> {
    with(&app, |l| Ok(l.session.signal_row(signal)))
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
    hit: vl_core::trace::TraceHit,
    /// The source line of the site, trimmed.
    text: String,
    scope_path: String,
}

#[tauri::command]
fn trace(app: State<App>, signal: i64, role: vl_core::trace::Role) -> CmdResult<Vec<TraceView>> {
    with(&app, |l| {
        let db = &l.session.db;
        let mut files: std::collections::HashMap<String, Vec<String>> = Default::default();
        Ok(vl_core::trace::trace(db, signal, role)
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

#[tauri::command]
fn diagnostics(app: State<App>) -> CmdResult<Vec<vl_core::design::Diagnostic>> {
    with(&app, |l| Ok(l.session.db.diagnostics().to_vec()))
}

/// Opens a file in the user's editor: `VL_EDITOR` with `{file}` and `{line}`, default `code -g {file}:{line}`.
#[tauri::command]
fn open_external(file: String, line: u32) -> CmdResult<()> {
    let tpl = std::env::var("VL_EDITOR").unwrap_or_else(|_| "code -g {file}:{line}".into());
    let parts: Vec<String> = tpl
        .split_whitespace()
        .map(|p| p.replace("{file}", &file).replace("{line}", &line.to_string()))
        .collect();
    let (cmd, args) = parts.split_first().ok_or("VL_EDITOR is empty")?;
    Command::new(cmd).args(args).spawn().map_err(err)?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .manage(App::default())
        .invoke_handler(tauri::generate_handler![
            startup_args,
            open_design,
            reindex,
            reload_wave,
            children,
            scope_source,
            annotations,
            track,
            struct_tracks,
            values_at,
            next_change,
            find_value,
            signal_row,
            signal_target,
            wave_target,
            diagnostics,
            trace,
            open_external
        ])
        .run(tauri::generate_context!())
        .expect("error while running vl");
}
