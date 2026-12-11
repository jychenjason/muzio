//! What the UI works with: one Design Database, at most one Waveform File, and their Binding.
use crate::binding::{Binding, ScopeBindingRule};
use crate::design::{DesignDb, Loc, ScopeId, SignalId};
use crate::search::{Cancelled, Control, Query, Search, SearchJob};
use crate::wave::Change;
use crate::alias::Alias;
use crate::value::{self, Radix};
use std::collections::HashMap;
use std::sync::Arc;
use crate::wave::Waveform;
use crate::{Error, Result};
use serde::Serialize;
use std::path::Path;

pub struct Session {
    /// Shared with searches that run without the Session.
    pub db: std::sync::Arc<DesignDb>,
    pub wave: Option<Waveform>,
    pub binding: Binding,
    pub rules: Vec<ScopeBindingRule>,
    /// Names for the values of signals (see [`crate::alias`]).
    aliases: HashMap<SignalId, Arc<Alias>>,
    /// Signals whose source was looked at for aliases, or whose alias the user set.
    alias_checked: std::collections::HashSet<SignalId>,
    sources: crate::alias::SourceCache,
}

#[derive(Debug, Serialize)]
pub struct ScopeNode {
    pub id: ScopeId,
    pub name: String,
    pub path: String,
    pub kind: String,
    pub def_name: Option<String>,
    pub target_path: Option<String>,
    pub has_children: bool,
    /// An Instance made by a macro: the line where the macro is used, and the expansion.
    pub macro_use: Option<MacroUse>,
}

#[derive(Debug, Serialize)]
pub struct MacroUse {
    pub line: u32,
    #[serde(flatten)]
    pub expansion: crate::design::MacroExpansion,
}

#[derive(Debug, Serialize)]
pub struct SignalRow {
    pub id: SignalId,
    pub name: String,
    pub path: String,
    pub kind: String,
    pub direction: Option<String>,
    pub ty: String,
    pub width: u32,
    pub dims: String,
    pub bound: bool,
    pub elements: Vec<SignalId>,
    /// A large array whose elements are made when asked for: their index range.
    pub lazy_range: Option<(i64, i64)>,
    pub is_struct: bool,
}

#[derive(Debug, Serialize)]
pub struct Children {
    pub scopes: Vec<ScopeNode>,
    pub signals: Vec<SignalRow>,
}

/// The source the source view shows for a scope: the Module of its enclosing Instance.
#[derive(Debug, Serialize)]
pub struct ScopeSource {
    pub scope: ScopeId,
    pub scope_path: String,
    pub instance: ScopeId,
    pub module: Option<String>,
    pub file: Option<String>,
    pub line: Option<u32>,
    /// Shown where `scope` is instantiated (its parent's Module), not its own Module.
    pub at_instantiation: bool,
}

#[derive(Debug, Serialize)]
pub struct Annotation {
    pub signal: SignalId,
    pub name: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrackChange {
    pub time: u64,
    pub bits: String,
    pub text: String,
    /// More changes follow before the next entry than one pixel can show.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dense: bool,
}

fn track_from(db: &DesignDb, g: &crate::design::Signal, wave_path: Option<String>, changes: &[Change], radix: Radix, alias: Option<&Alias>) -> Track {
    let changes = changes
        .iter()
        .map(|c| TrackChange {
            time: c.time,
            bits: c.bits.clone(),
            text: value::format_as(&c.bits, radix, db, g.type_id, alias),
            dense: c.dense,
        })
        .collect();
    Track { signal: g.id, path: g.path.clone(), wave_path, width: g.width, changes }
}

/// Some bits of a Signal: `width` of them from bit `lsb` (0 is the rightmost).
#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub struct Slice {
    pub lsb: u32,
    pub width: u32,
}

impl Slice {
    fn of(self, bits: &str) -> Option<&str> {
        let hi = bits.len().checked_sub((self.lsb + self.width) as usize)?;
        bits.get(hi..hi + self.width as usize)
    }

    /// The changes of these bits among a Signal's.
    fn changes(self, all: &[Change]) -> Vec<Change> {
        let mut out: Vec<Change> = Vec::new();
        for c in all {
            let Some(bits) = self.of(&c.bits) else { continue };
            if c.dense || out.last().map_or(true, |l| l.dense || l.bits != bits) {
                out.push(Change { time: c.time, bits: bits.to_string(), dense: c.dense });
            }
        }
        out
    }
}

/// A row to read: a Signal (with its struct fields), or some of its bits.
#[derive(Debug, Clone, Copy)]
pub struct RowRequest {
    pub signal: SignalId,
    pub fields: bool,
    pub slice: Option<Slice>,
}

/// [`track_from`] of the bits `slice` (their values are plain numbers: no type, no alias).
fn sliced_track(g: &crate::design::Signal, wave_path: Option<String>, changes: &[Change], radix: Radix, slice: Slice) -> Track {
    let changes = slice
        .changes(changes)
        .into_iter()
        .map(|c| TrackChange { time: c.time, text: value::format_radix(&c.bits, radix), bits: c.bits, dense: c.dense })
        .collect();
    Track { signal: g.id, path: g.path.clone(), wave_path, width: slice.width, changes }
}

fn fields_from(db: &DesignDb, tid: crate::design::TypeId, changes: &[Change], radix: Radix) -> Vec<(String, Vec<TrackChange>)> {
    let mut fields: Vec<(String, Vec<TrackChange>)> = Vec::new();
    for c in changes {
        for (i, (name, bits, ft)) in value::struct_fields(&c.bits, db, tid).into_iter().enumerate() {
            if fields.len() <= i {
                fields.push((name.to_string(), vec![]));
            }
            let text = value::format(&bits, radix, db, ft);
            let list = &mut fields[i].1;
            if c.dense || list.last().map_or(true, |l| l.bits != bits) {
                list.push(TrackChange { time: c.time, bits, text, dense: c.dense });
            }
        }
    }
    fields
}

/// A Track and, when asked for, its struct field tracks.
#[derive(Debug, Clone, Serialize)]
pub struct TrackData {
    pub track: Track,
    pub fields: Option<Vec<(String, Vec<TrackChange>)>>,
}

/// The outcome of [`Session::fetch_track`]: answered at once, or a job to run.
pub enum Fetch {
    Done(TrackData),
    Job(TrackJob),
}

/// Reads a track window from the FST file through a reader of its own, without the Session.
pub struct TrackJob {
    path: std::path::PathBuf,
    items: Vec<TrackItem>,
    view: View,
    radix: Radix,
    db: std::sync::Arc<DesignDb>,
}

/// One row of a [`TrackJob`]: its place in the request, and what to read for it.
struct TrackItem {
    slot: usize,
    sig: crate::search::Sig,
    signal: SignalId,
    wave_path: String,
    fields: bool,
    slice: Option<Slice>,
    alias: Option<Arc<Alias>>,
}

impl TrackJob {
    /// Reads the Tracks of all its rows in one pass over the file; each comes with its place in
    /// the request it was made for.
    pub fn run(&self, ctl: &Control) -> std::result::Result<Vec<(usize, TrackData)>, Cancelled> {
        // Reading is bound by decompression, so it is spread over threads. A window that covers
        // much of the file is cut into stretches of time, each read for all rows: the busiest row
        // (a clock) is shared too, so the threads finish together. A narrow window lies in few
        // sections of the file, so its rows are shared among threads instead.
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(16);
        let end = self.items.iter().map(|i| i.sig.end).max().unwrap_or(0);
        let wide = self.view.t1.min(end).saturating_sub(self.view.t0) > end / 64;
        let (groups, parts) = if wide { (1, threads) } else { (self.items.len().clamp(1, threads), 1) };
        let chunk = self.items.len().div_ceil(groups).max(1);
        let groups: Vec<&[TrackItem]> = self.items.chunks(chunk).collect();
        let shares: Vec<std::sync::atomic::AtomicU64> = (0..groups.len() * parts).map(|_| Default::default()).collect();
        let hook = |g: usize, part: usize, done: f64| {
            shares[g * parts + part].store(done.to_bits(), std::sync::atomic::Ordering::Relaxed);
            let all: f64 = shares.iter().map(|x| f64::from_bits(x.load(std::sync::atomic::Ordering::Relaxed))).sum();
            ctl.report(all / shares.len() as f64);
            ctl.is_cancelled()
        };
        let read = |g: usize, items: &[TrackItem]| -> std::result::Result<Vec<Vec<Change>>, Cancelled> {
            let sigs: Vec<_> = items.iter().map(|i| i.sig).collect();
            let h = |part: usize, done: f64| hook(g, part, done);
            match crate::search::windows_parallel(&self.path, &sigs, self.view.t0, self.view.t1, self.view.min_dt(), parts, &h) {
                Ok(w) => Ok(w),
                Err(crate::search::Stop::Aborted) => Err(Cancelled),
                Err(crate::search::Stop::Unreadable) => Ok(vec![vec![]; sigs.len()]),
            }
        };
        let windows: Vec<Vec<Change>> = if groups.len() == 1 {
            read(0, groups[0])?
        } else {
            let results: Vec<_> = std::thread::scope(|sc| {
                let read = &read;
                let handles: Vec<_> = groups.iter().enumerate().map(|(g, items)| sc.spawn(move || read(g, items))).collect();
                handles.into_iter().map(|h| h.join().unwrap_or(Err(Cancelled))).collect()
            });
            let mut all = Vec::with_capacity(self.items.len());
            for r in results {
                all.extend(r?);
            }
            all
        };
        let mut out = Vec::new();
        for (item, changes) in self.items.iter().zip(windows) {
            let g = self.db.signal(item.signal).ok_or(Cancelled)?;
            if let Some(slice) = item.slice {
                let track = sliced_track(g, Some(item.wave_path.clone()), &changes, self.radix, slice);
                out.push((item.slot, TrackData { track, fields: None }));
                continue;
            }
            let track = track_from(&self.db, g, Some(item.wave_path.clone()), &changes, self.radix, item.alias.as_deref());
            let fields = match (item.fields, g.type_id) {
                (true, Some(tid)) => Some(fields_from(&self.db, tid, &changes, self.radix)),
                _ => None,
            };
            out.push((item.slot, TrackData { track, fields }));
        }
        ctl.finished();
        Ok(out)
    }

    /// Places in the request of the rows this job reads.
    pub fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        self.items.iter().map(|i| i.slot)
    }
}

/// The part of the waveform the UI draws: a time window at a pixel resolution.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub struct View {
    pub t0: u64,
    pub t1: u64,
    pub px: u64,
}

impl View {
    fn min_dt(&self) -> u64 {
        (self.t1.saturating_sub(self.t0) / self.px.max(1)).max(1)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Track {
    pub signal: SignalId,
    pub path: String,
    pub wave_path: Option<String>,
    pub width: u32,
    /// Empty when the Signal is Unbound ("no data").
    pub changes: Vec<TrackChange>,
}

/// Where a Signal lives: what the RTL side jumps to.
#[derive(Debug, Serialize)]
pub struct SignalTarget {
    pub signal: SignalId,
    pub path: String,
    pub scope: ScopeId,
    pub scope_path: String,
    pub loc: Option<Loc>,
}

impl Session {
    pub fn open(db_path: impl AsRef<Path>, wave_path: Option<&Path>, rules: Vec<ScopeBindingRule>) -> Result<Self> {
        let db = std::sync::Arc::new(DesignDb::open(db_path)?);
        let wave = wave_path.map(Waveform::open).transpose()?;
        let mut s = Session { db, wave, binding: Binding::default(), rules, aliases: HashMap::new(), alias_checked: Default::default(), sources: Default::default() };
        s.rebind();
        Ok(s)
    }

    pub fn rebind(&mut self) {
        self.binding = match &self.wave {
            Some(w) => Binding::build(&self.db, w.var_paths(), &self.rules),
            None => Binding::default(),
        };
    }

    pub fn children(&self, scope: ScopeId) -> Result<Children> {
        let s = self.db.scope(scope).ok_or_else(|| Error::Other(format!("no scope {scope}")))?;
        let scopes = s
            .children
            .iter()
            .filter_map(|id| self.db.scope(*id))
            .map(|c| ScopeNode {
                id: c.id,
                name: c.name.clone(),
                path: c.path.clone(),
                kind: c.kind.clone(),
                def_name: c.def_name.clone(),
                target_path: c.target_path.clone(),
                has_children: !c.children.is_empty() || !c.signals.is_empty(),
                macro_use: self.db.macro_expansion(c.id).zip(c.loc.as_ref()).map(|(e, l)| MacroUse { line: l.line, expansion: e.clone() }),
            })
            .collect();
        let signals = s.signals.iter().filter_map(|id| self.signal_row(*id)).collect();
        Ok(Children { scopes, signals })
    }

    pub fn signal_row(&self, id: SignalId) -> Option<SignalRow> {
        let g = self.db.signal(id)?;
        let is_struct = g.type_id.and_then(|t| self.db.type_info(t)).is_some_and(|t| t.kind == "struct");
        Some(SignalRow {
            id,
            name: g.name.clone(),
            path: g.path.clone(),
            kind: g.kind.clone(),
            direction: g.direction.clone(),
            ty: g.ty.clone(),
            width: g.width,
            dims: g.dims.clone(),
            bound: self.binding.wave_path(id).is_some(),
            elements: g.elements.clone(),
            lazy_range: g.lazy_range,
            is_struct,
        })
    }

    /// The nearest Instance at or above `scope` (generate blocks live in their Instance's source).
    fn enclosing_instance(&self, mut scope: ScopeId) -> ScopeId {
        while let Some(s) = self.db.scope(scope) {
            if matches!(s.kind.as_str(), "module" | "interface" | "program" | "virtual_top") {
                return scope;
            }
            match s.parent {
                Some(p) => scope = p,
                None => break,
            }
        }
        scope
    }

    pub fn scope_source(&self, scope: ScopeId) -> Result<ScopeSource> {
        let s = self.db.scope(scope).ok_or_else(|| Error::Other(format!("no scope {scope}")))?;
        let inst_id = self.enclosing_instance(scope);
        let inst = self.db.scope(inst_id).unwrap();
        // An Instance shows its Module; a scope inside one (a generate or begin-end block, a
        // function, an interface port) the place in it where it is.
        let at = if scope == inst_id { inst.def_loc.as_ref() } else { s.loc.as_ref().or(inst.def_loc.as_ref()) };
        Ok(ScopeSource {
            scope,
            scope_path: s.path.clone(),
            instance: inst_id,
            module: inst.def_name.clone(),
            file: at.map(|l| l.file.clone()),
            line: at.map(|l| l.line),
            at_instantiation: false,
        })
    }

    /// The source where Instance `scope` is instantiated: its parent's Module, at the line of
    /// the instantiation, with the parent's values. A Top, a generate block or an Instance
    /// without a known place: as `scope_source`.
    pub fn instantiation_source(&self, scope: ScopeId) -> Result<ScopeSource> {
        let s = self.db.scope(scope).ok_or_else(|| Error::Other(format!("no scope {scope}")))?;
        let instance = matches!(s.kind.as_str(), "module" | "interface" | "program");
        match (instance, s.parent, s.loc.as_ref()) {
            // A Top's parent is the virtual top: no source of its own.
            (true, Some(parent), Some(loc)) if parent != self.db.virtual_top().id => {
                let mut src = self.scope_source(parent)?;
                src.scope = scope;
                src.scope_path = s.path.clone();
                src.file = Some(loc.file.clone());
                src.line = Some(loc.line);
                src.at_instantiation = true;
                Ok(src)
            }
            _ => self.scope_source(scope),
        }
    }

    /// Values at `time` of every Signal visible in the source of `scope`'s Instance
    /// (its own signals and those of its generate blocks), for the source view.
    pub fn annotations(&mut self, scope: ScopeId, time: u64, radix: Radix) -> Vec<Annotation> {
        let inst = self.enclosing_instance(scope);
        let mut ids = Vec::new();
        let mut stack = vec![inst];
        while let Some(sid) = stack.pop() {
            let Some(s) = self.db.scope(sid) else { continue };
            for id in &s.signals {
                ids.push(*id);
                ids.extend(self.db.signal(*id).map(|g| g.elements.clone()).unwrap_or_default());
            }
            for c in &s.children {
                if self.db.scope(*c).is_some_and(|c| c.kind == "generate") {
                    stack.push(*c);
                }
            }
        }
        let Some(wave) = self.wave.as_mut() else { return vec![] };
        let ids: Vec<SignalId> = ids.into_iter().filter(|id| self.binding.wave_path(*id).is_some()).collect();
        let paths: Vec<&str> = ids.iter().filter_map(|id| self.binding.wave_path(*id)).collect();
        let values = wave.values_at(&paths, time);
        let mut out = Vec::new();
        for (id, bits) in ids.into_iter().zip(values) {
            let g = self.db.signal(id).unwrap();
            if let Some(bits) = bits {
                let r = radix;
                let alias = if g.kind == "parameter" { None } else { self.aliases.get(&id).cloned() };
                out.push(Annotation { signal: id, name: g.name.clone(), text: value::format_as(&bits, r, &self.db, g.type_id, alias.as_deref()) });
            }
        }
        out
    }

    /// The changes of `signal` to draw in `view`.
    pub fn track(&mut self, signal: SignalId, radix: Radix, view: View) -> Result<Track> {
        let alias = self.alias(signal);
        let db = self.db.clone();
        let g = db.signal(signal).ok_or_else(|| Error::Other(format!("no signal {signal}")))?;
        let wave_path = self.binding.wave_path(signal).map(str::to_string);
        let mut changes = Vec::new();
        if let (Some(wp), Some(wave)) = (&wave_path, self.wave.as_mut()) {
            changes = wave.window(wp, view.t0, view.t1, view.min_dt()).unwrap_or_default();
        }
        Ok(track_from(&db, g, wave_path, &changes, radix, alias.as_deref()))
    }

    /// [`Self::track`] and, with `fields`, [`Self::struct_tracks`]. A signal in memory is answered
    /// at once; one that is not is read from the FST file by a job that can run on another
    /// thread, without the Session.
    pub fn fetch_track(&mut self, signal: SignalId, radix: Radix, view: View, fields: bool) -> Result<Fetch> {
        let (mut done, job) = self.fetch_tracks(&[(signal, fields)], radix, view)?;
        Ok(match job {
            Some(job) => Fetch::Job(job),
            None => Fetch::Done(done.pop().flatten().expect("answered")),
        })
    }

    /// [`Self::fetch_track`] for many rows `(signal, fields)`: the ones answered at once are
    /// `Some`; the others are read by one job, in a single pass over the file.
    pub fn fetch_tracks(&mut self, rows: &[(SignalId, bool)], radix: Radix, view: View) -> Result<(Vec<Option<TrackData>>, Option<TrackJob>)> {
        let rows: Vec<_> = rows.iter().map(|&(signal, fields)| RowRequest { signal, fields, slice: None }).collect();
        self.fetch_rows(&rows, radix, view)
    }

    /// [`Self::fetch_tracks`], of which some rows may be bits of a Signal.
    pub fn fetch_rows(&mut self, rows: &[RowRequest], radix: Radix, view: View) -> Result<(Vec<Option<TrackData>>, Option<TrackJob>)> {
        let mut done = Vec::with_capacity(rows.len());
        let mut items = Vec::new();
        for (slot, &RowRequest { signal, fields, slice }) in rows.iter().enumerate() {
            let alias = self.alias(signal);
            let g = self.db.signal(signal).ok_or_else(|| Error::Other(format!("no signal {signal}")))?;
            if let (Some(wp), Some(wave)) = (self.binding.wave_path(signal), self.wave.as_ref()) {
                if let Some(sig) = wave.unloaded(wp).and_then(|sr| wave.search_sig(sr)) {
                    let fields = fields && g.type_id.is_some();
                    items.push(TrackItem { slot, sig, signal, wave_path: wp.to_string(), fields, slice, alias });
                    done.push(None);
                    continue;
                }
            }
            if let Some(slice) = slice {
                let wave_path = self.binding.wave_path(signal).map(str::to_string);
                let changes = match (&wave_path, self.wave.as_mut()) {
                    (Some(wp), Some(wave)) => wave.window(wp, view.t0, view.t1, view.min_dt()).unwrap_or_default(),
                    _ => vec![],
                };
                let track = sliced_track(g, wave_path, &changes, radix, slice);
                done.push(Some(TrackData { track, fields: None }));
                continue;
            }
            let track = self.track(signal, radix, view)?;
            let fields = if fields { Some(self.struct_tracks(signal, radix, view)?) } else { None };
            done.push(Some(TrackData { track, fields }));
        }
        let job = (!items.is_empty()).then(|| TrackJob {
            path: self.wave.as_ref().expect("items need a waveform").path().to_path_buf(),
            items,
            view,
            radix,
            db: self.db.clone(),
        });
        Ok((done, job))
    }

    /// Values of `signals` at `time` (`None` for Unbound ones).
    pub fn values_at(&mut self, signals: &[SignalId], time: u64, radix: Radix) -> Vec<Option<String>> {
        self.values_of(&signals.iter().map(|s| (*s, None)).collect::<Vec<_>>(), time, radix)
    }

    /// [`Self::values_at`], of which some may be bits of a Signal.
    pub fn values_of(&mut self, signals: &[(SignalId, Option<Slice>)], time: u64, radix: Radix) -> Vec<Option<String>> {
        let Some(wave) = self.wave.as_mut() else { return vec![None; signals.len()] };
        let paths: Vec<&str> = signals.iter().filter_map(|(id, _)| self.binding.wave_path(*id)).collect();
        let mut values = wave.values_at(&paths, time).into_iter();
        signals
            .iter()
            .map(|(id, slice)| {
                let g = self.db.signal(*id)?;
                self.binding.wave_path(*id)?;
                let bits = values.next()??;
                if let Some(s) = slice {
                    return s.of(&bits).map(|b| value::format_radix(b, radix));
                }
                Some(value::format_as(&bits, radix, &self.db, g.type_id, self.aliases.get(id).map(|a| &**a)))
            })
            .collect()
    }

    /// Struct fields of a struct-typed Signal at each change, as separate tracks keyed by field name.
    pub fn struct_tracks(&mut self, signal: SignalId, radix: Radix, view: View) -> Result<Vec<(String, Vec<TrackChange>)>> {
        let Some(tid) = self.db.signal(signal).and_then(|g| g.type_id) else { return Ok(vec![]) };
        let mut changes = Vec::new();
        if let (Some(wp), Some(wave)) = (self.binding.wave_path(signal), self.wave.as_mut()) {
            changes = wave.window(wp, view.t0, view.t1, view.min_dt()).unwrap_or_default();
        }
        Ok(fields_from(&self.db, tid, &changes, radix))
    }

    pub fn next_change(&mut self, signal: SignalId, t: u64, forward: bool) -> Option<u64> {
        let wp = self.binding.wave_path(signal)?;
        self.wave.as_mut()?.next_change(wp, t, forward)
    }

    /// Next time after `t` where `signal` shows `text` (as displayed, case-insensitive).
    pub fn find_value(&mut self, signal: SignalId, t: u64, text: &str, radix: Radix) -> Option<u64> {
        let g = self.db.signal(signal)?;
        let wp = self.binding.wave_path(signal)?;
        let alias = self.aliases.get(&signal).cloned();
        let m = crate::search::value_matcher(&self.db, g.type_id, text, radix, alias);
        self.wave.as_mut()?.find(wp, t, m)
    }

    /// Starts an edge or value search of `signal` from `t`. A signal already in memory is
    /// answered at once; one that is not is searched in the FST file by a job that can run on
    /// another thread, without the Session.
    pub fn search(&mut self, signal: SignalId, t: u64, query: Query) -> Search {
        let (Some(g), Some(wp)) = (self.db.signal(signal), self.binding.wave_path(signal)) else {
            return Search::Done(None);
        };
        let type_id = g.type_id;
        if let Some(wave) = self.wave.as_ref() {
            if let Some(sig) = wave.unloaded(wp).and_then(|sr| wave.search_sig(sr)) {
                let path = wave.path().to_path_buf();
                let alias = self.aliases.get(&signal).cloned();
                return Search::Job(SearchJob { path, sig, t, query, db: self.db.clone(), type_id, alias });
            }
        }
        Search::Done(match query {
            Query::Edge { forward } => self.next_change(signal, t, forward),
            Query::Value { text, radix } => self.find_value(signal, t, &text, radix),
        })
    }

    pub fn signal_target(&self, signal: SignalId) -> Option<SignalTarget> {
        let g = self.db.signal(signal)?;
        let s = self.db.scope(g.scope)?;
        Some(SignalTarget { signal, path: g.path.clone(), scope: s.id, scope_path: s.path.clone(), loc: g.loc.clone() })
    }

    /// For a waveform signal dropped on the RTL side: the design Signal it is bound to.
    pub fn target_of_wave_path(&self, wave_path: &str) -> Option<SignalTarget> {
        self.signal_target(self.binding.design_signal(wave_path)?)
    }

    pub fn end_time(&self) -> u64 {
        self.wave.as_ref().map_or(0, |w| w.end_time())
    }

    pub fn timescale_fs(&self) -> u64 {
        self.wave.as_ref().map_or(1000, |w| w.timescale_fs())
    }

    /// The names shown for `signal`'s values. The first time a signal is asked about, its
    /// source is looked at: an FSM kept in parameters gets its state names.
    pub fn alias(&mut self, signal: SignalId) -> Option<Arc<Alias>> {
        if self.alias_checked.insert(signal) {
            let found = crate::alias::from_source(&self.db, signal, &mut self.sources, crate::alias::Evidence::Fsm);
            if !found.is_empty() {
                self.aliases.insert(signal, Arc::new(found.into_iter().collect()));
            }
        }
        self.aliases.get(&signal).cloned()
    }

    /// `signal`'s alias as (value, name) in value order; empty when it has none.
    pub fn alias_list(&mut self, signal: SignalId) -> Vec<(u64, String)> {
        let mut v: Vec<(u64, String)> = self.alias(signal).map(|a| a.iter().map(|(k, n)| (*k, n.clone())).collect()).unwrap_or_default();
        v.sort_by_key(|(k, _)| *k);
        v
    }

    /// Sets `signal`'s alias; an empty one removes it (and it is not looked for again).
    pub fn set_alias(&mut self, signal: SignalId, names: Vec<(u64, String)>) {
        self.alias_checked.insert(signal);
        if names.is_empty() {
            self.aliases.remove(&signal);
        } else {
            self.aliases.insert(signal, Arc::new(names.into_iter().collect()));
        }
    }

    /// What the source gives for `signal`'s alias (see [`crate::alias::from_source`]).
    pub fn alias_from_source(&mut self, signal: SignalId) -> Vec<(u64, String)> {
        crate::alias::from_source(&self.db, signal, &mut crate::alias::SourceCache::default(), crate::alias::Evidence::Any)
    }

    /// Which driver of `signal` made its value at `t` (see [`crate::active`]).
    pub fn active_driver(&mut self, signal: SignalId, t: u64) -> ActiveDriver {
        use crate::active::{self, Candidate, Verdict};
        let db = self.db.clone();
        let Some(g) = db.signal(signal) else { return ActiveDriver { time: None, bits: None, candidates: vec![] } };
        let (width, type_id) = (g.width, g.type_id);
        let (time, bits) = match (self.binding.wave_path(signal).map(str::to_string), self.wave.as_mut()) {
            (Some(wp), Some(w)) => {
                // The last change at or before `t`; a value never changed: from the start.
                let tc = w.next_change(&wp, t.saturating_add(1), false).or_else(|| w.value_at(&wp, t).map(|_| 0));
                (tc, tc.and_then(|tc| w.value_at(&wp, tc)))
            }
            _ => (None, None),
        };
        let mut files: std::collections::HashMap<String, String> = Default::default();
        let mut out = vec![];
        for hit in crate::trace::trace(&db, signal, crate::trace::Role::Driver) {
            let text = files.entry(hit.loc.file.clone()).or_insert_with(|| std::fs::read_to_string(&hit.loc.file).unwrap_or_default());
            let rhs = active::rhs_at(text, hit.loc.line, hit.loc.col);
            let at = time.map(|tc| if active::reads_at_change(&hit.kind) { tc } else { tc.saturating_sub(1) });
            let scope = db.signal(hit.signal).and_then(|h| db.scope(h.scope)).map(|s| s.path.clone()).unwrap_or_default();
            let rhs_bits = match (&rhs, at) {
                (Some(r), Some(at)) => active::eval(r, width, type_id, &db, &mut |name| self.bits_of_name(&db, &scope, name, at)),
                _ => None,
            };
            let verdict = match (&rhs_bits, &bits) {
                (Some(a), Some(b)) if active::same(a, b, width) => Verdict::Matches,
                (Some(_), Some(_)) => Verdict::Differs,
                _ => Verdict::Unknown,
            };
            out.push(Candidate { hit, rhs, rhs_bits, at, verdict });
        }
        ActiveDriver { time, bits, candidates: active::rank(out) }
    }

    /// Bits at `at` of `name` as written in `scope`'s source: looked up from `scope` outwards (a
    /// name of the Module, used inside a generate block), then as a full path.
    fn bits_of_name(&mut self, db: &DesignDb, scope: &str, name: &str, at: u64) -> Option<String> {
        let mut prefix = scope.to_string();
        loop {
            let full = if prefix.is_empty() { name.to_string() } else { format!("{prefix}.{name}") };
            if let Some(b) = self.bits_of_path(db, &full, at) {
                return Some(b);
            }
            if prefix.is_empty() {
                return None;
            }
            prefix.truncate(prefix.rfind('.').unwrap_or(0));
        }
    }

    /// Bits at `at` of a Signal's path, followed by struct fields (`.f`) and bit selects (`[i]`,
    /// `[hi:lo]`, counted from bit 0 at the right).
    fn bits_of_path(&mut self, db: &DesignDb, path: &str, at: u64) -> Option<String> {
        let mut cut = path.len();
        loop {
            if let Some(g) = db.signal_by_path(&path[..cut]) {
                let wp = self.binding.wave_path(g.id)?.to_string();
                let mut bits = self.wave.as_mut()?.value_at(&wp, at)?;
                let mut ty = g.type_id;
                let mut rest = &path[cut..];
                while !rest.is_empty() {
                    if let Some(r) = rest.strip_prefix('.') {
                        let end = r.find(['.', '[']).unwrap_or(r.len());
                        let (_, b, t) = value::struct_fields(&bits, db, ty?).into_iter().find(|f| f.0 == &r[..end])?;
                        (bits, ty, rest) = (b, t, &r[end..]);
                    } else if let Some(r) = rest.strip_prefix('[') {
                        let close = r.find(']')?;
                        let (hi, lo) = match r[..close].split_once(':') {
                            Some((h, l)) => (h.trim().parse::<usize>().ok()?, l.trim().parse::<usize>().ok()?),
                            None => (r[..close].trim().parse().ok()?, r[..close].trim().parse().ok()?),
                        };
                        if hi < lo || hi >= bits.len() {
                            return None;
                        }
                        bits = bits[bits.len() - 1 - hi..bits.len() - lo].to_string();
                        (ty, rest) = (None, &r[close + 1..]);
                    } else {
                        return None;
                    }
                }
                return Some(bits);
            }
            cut = path[..cut].rfind(['.', '['])?;
            if cut == 0 {
                return None;
            }
        }
    }
}

pub use crate::active::ActiveDriver;
