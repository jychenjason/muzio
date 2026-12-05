//! What the UI works with: one Design Database, at most one Waveform File, and their Binding.
use crate::binding::{Binding, ScopeBindingRule};
use crate::design::{DesignDb, Loc, ScopeId, SignalId};
use crate::search::{Cancelled, Control, Query, Search, SearchJob};
use crate::wave::Change;
use crate::value::{self, Radix};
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
    pub bound: bool,
    pub elements: Vec<SignalId>,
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

fn track_from(db: &DesignDb, g: &crate::design::Signal, wave_path: Option<String>, changes: &[Change], radix: Radix) -> Track {
    let changes = changes
        .iter()
        .map(|c| TrackChange {
            time: c.time,
            bits: c.bits.clone(),
            text: value::format(&c.bits, radix, db, g.type_id),
            dense: c.dense,
        })
        .collect();
    Track { signal: g.id, path: g.path.clone(), wave_path, width: g.width, changes }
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
    sig: crate::search::Sig,
    signal: SignalId,
    wave_path: String,
    view: View,
    radix: Radix,
    fields: bool,
    db: std::sync::Arc<DesignDb>,
}

impl TrackJob {
    pub fn run(&self, ctl: &Control) -> std::result::Result<TrackData, Cancelled> {
        let g = self.db.signal(self.signal).ok_or(Cancelled)?;
        let changes = match crate::search::open_reader(&self.path) {
            Some(mut r) => {
                let mut hook = ctl.hook();
                match crate::search::window(&mut r, self.sig, self.view.t0, self.view.t1, self.view.min_dt(), &mut hook) {
                    Ok(c) => c,
                    Err(crate::search::Stop::Aborted) => return Err(Cancelled),
                    Err(crate::search::Stop::Unreadable) => vec![],
                }
            }
            None => vec![],
        };
        let track = track_from(&self.db, g, Some(self.wave_path.clone()), &changes, self.radix);
        let fields = match (self.fields, g.type_id) {
            (true, Some(tid)) => Some(fields_from(&self.db, tid, &changes, self.radix)),
            _ => None,
        };
        ctl.finished();
        Ok(TrackData { track, fields })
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
        let mut s = Session { db, wave, binding: Binding::default(), rules };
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
            bound: self.binding.wave_path(id).is_some(),
            elements: g.elements.clone(),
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
        // A generate block jumps to its own location inside the Module; an Instance to its Module.
        let at = if s.kind == "generate" { s.loc.as_ref() } else { inst.def_loc.as_ref() };
        Ok(ScopeSource {
            scope,
            scope_path: s.path.clone(),
            instance: inst_id,
            module: inst.def_name.clone(),
            file: inst.def_loc.as_ref().map(|l| l.file.clone()),
            line: at.map(|l| l.line),
        })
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
                // Parameters read as numbers, whatever the radix.
                let r = if g.kind == "parameter" { Radix::Dec } else { radix };
                out.push(Annotation { signal: id, name: g.name.clone(), text: value::format(&bits, r, &self.db, g.type_id) });
            }
        }
        out
    }

    /// The changes of `signal` to draw in `view`.
    pub fn track(&mut self, signal: SignalId, radix: Radix, view: View) -> Result<Track> {
        let g = self.db.signal(signal).ok_or_else(|| Error::Other(format!("no signal {signal}")))?;
        let wave_path = self.binding.wave_path(signal).map(str::to_string);
        let mut changes = Vec::new();
        if let (Some(wp), Some(wave)) = (&wave_path, self.wave.as_mut()) {
            changes = wave.window(wp, view.t0, view.t1, view.min_dt()).unwrap_or_default();
        }
        Ok(track_from(&self.db, g, wave_path, &changes, radix))
    }

    /// [`Self::track`] and, with `fields`, [`Self::struct_tracks`]. A signal in memory is answered
    /// at once; one that is not is read from the FST file by a job that can run on another
    /// thread, without the Session.
    pub fn fetch_track(&mut self, signal: SignalId, radix: Radix, view: View, fields: bool) -> Result<Fetch> {
        let g = self.db.signal(signal).ok_or_else(|| Error::Other(format!("no signal {signal}")))?;
        if let (Some(wp), Some(wave)) = (self.binding.wave_path(signal), self.wave.as_ref()) {
            if let Some(sig) = wave.unloaded(wp).and_then(|sr| wave.search_sig(sr)) {
                return Ok(Fetch::Job(TrackJob {
                    path: wave.path().to_path_buf(),
                    sig,
                    signal,
                    wave_path: wp.to_string(),
                    view,
                    radix,
                    fields: fields && g.type_id.is_some(),
                    db: self.db.clone(),
                }));
            }
        }
        let track = self.track(signal, radix, view)?;
        let fields = if fields { Some(self.struct_tracks(signal, radix, view)?) } else { None };
        Ok(Fetch::Done(TrackData { track, fields }))
    }

    /// Values of `signals` at `time` (`None` for Unbound ones).
    pub fn values_at(&mut self, signals: &[SignalId], time: u64, radix: Radix) -> Vec<Option<String>> {
        let Some(wave) = self.wave.as_mut() else { return vec![None; signals.len()] };
        let paths: Vec<&str> = signals.iter().filter_map(|id| self.binding.wave_path(*id)).collect();
        let mut values = wave.values_at(&paths, time).into_iter();
        signals
            .iter()
            .map(|id| {
                let g = self.db.signal(*id)?;
                self.binding.wave_path(*id)?;
                let bits = values.next()??;
                Some(value::format(&bits, radix, &self.db, g.type_id))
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
        let m = crate::search::value_matcher(&self.db, g.type_id, text, radix);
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
                return Search::Job(SearchJob { path, sig, t, query, db: self.db.clone(), type_id });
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
}
