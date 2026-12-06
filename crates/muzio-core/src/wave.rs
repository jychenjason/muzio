//! Waveform File access (VCD / FST) through `wellen`.
use crate::Result;
use std::collections::HashMap;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use wellen::{simple, SignalRef, SignalValueRef, TimeTableIdx, VarRef};

pub struct Waveform {
    hier: wellen::Hierarchy,
    /// Time table and loaded signal histories. Read at open for a VCD; for an FST only when a
    /// signal must be loaded whole, as everything else reads the file around the times needed
    /// (the time table of a long FST alone takes gigabytes).
    body: Option<simple::Waveform>,
    /// First and last time of the file.
    start: u64,
    end: u64,
    vars: HashMap<String, VarRef>,
    /// Variable paths in file order.
    order: Vec<String>,
    path: PathBuf,
    is_fst: bool,
    /// Second reader of an FST file, for values at a time without loading whole histories.
    fst: Option<crate::search::Reader>,
}

/// One value change: time and the value as a bit string (MSB first; may contain x/z).
/// `dense`: more changes follow before the next entry than can be drawn (closer than one pixel).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Change {
    pub time: u64,
    pub bits: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dense: bool,
}

impl Waveform {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let is_fst = std::fs::File::open(path.as_ref())
            .map(|f| fst_reader::is_fst_file(&mut BufReader::new(f)))
            .unwrap_or(false);
        let (hier, body, start, end) = if is_fst {
            let header = wellen::viewers::read_header_from_file(path.as_ref(), &wellen::LoadOptions::default())?;
            let r = crate::search::open_reader(path.as_ref())
                .ok_or_else(|| crate::Error::Other(format!("{}: cannot read the FST header", path.as_ref().display())))?;
            let fh = r.get_header();
            (header.hierarchy, None, fh.start_time, fh.end_time)
        } else {
            let inner = simple::read(path.as_ref())?;
            let tt = inner.time_table();
            let (start, end) = (tt.first().copied().unwrap_or(0), tt.last().copied().unwrap_or(0));
            (inner.hierarchy().clone(), Some(inner), start, end)
        };
        let h = &hier;
        let mut vars = HashMap::new();
        let mut order = Vec::new();
        for v in h.all_vars() {
            let name = h[v].full_name(h);
            if vars.insert(name.clone(), v).is_none() {
                order.push(name);
            }
        }
        Ok(Self { hier, body, start, end, vars, order, path: path.as_ref().to_path_buf(), is_fst, fst: None })
    }

    pub fn var_paths(&self) -> impl Iterator<Item = &str> {
        self.order.iter().map(String::as_str)
    }

    /// Every scope that holds a variable, at any depth, sorted.
    pub fn scope_paths(&self) -> Vec<String> {
        let mut out = std::collections::BTreeSet::new();
        for p in &self.order {
            for (i, _) in p.match_indices('.') {
                out.insert(p[..i].to_string());
            }
        }
        out.into_iter().collect()
    }

    /// Timescale of one time unit, in femtoseconds.
    pub fn timescale_fs(&self) -> u64 {
        use wellen::TimescaleUnit::*;
        let Some(ts) = self.hier.timescale() else { return 1_000 };
        let unit: u64 = match ts.unit {
            ZeptoSeconds | AttoSeconds | FemtoSeconds => 1,
            PicoSeconds => 1_000,
            NanoSeconds => 1_000_000,
            MicroSeconds => 1_000_000_000,
            MilliSeconds => 1_000_000_000_000,
            Seconds => 1_000_000_000_000_000,
            Unknown => 1_000,
        };
        unit * ts.factor as u64
    }

    pub fn end_time(&self) -> u64 {
        self.end
    }

    fn load(&mut self, path: &str) -> Option<wellen::SignalRef> {
        let sr = self.signal_ref(path)?;
        // wellen re-reads the file even for an empty request: only ask for what is missing.
        if !self.loaded(sr) {
            self.body_mut()?.load_signals(&[sr]);
        }
        Some(sr)
    }

    /// Loads all of `paths` in one multi-threaded pass over the file.
    pub fn load_many(&mut self, paths: &[&str]) {
        let h = &self.hier;
        let mut missing: Vec<_> = paths
            .iter()
            .filter_map(|p| self.vars.get(*p).copied().or_else(|| self.slice(p).map(|s| s.0)).map(|v| h[v].signal_ref()))
            .filter(|sr| !self.loaded(*sr))
            .collect();
        missing.sort();
        missing.dedup();
        if !missing.is_empty() {
            if let Some(b) = self.body_mut() {
                b.load_signals_multi_threaded(&missing);
            }
        }
    }

    fn signal_ref(&self, path: &str) -> Option<SignalRef> {
        let v = match self.vars.get(path) {
            Some(v) => *v,
            None => self.slice(path)?.0,
        };
        Some(self.hier[v].signal_ref())
    }

    /// `x[i]` when the file has no variable of that name but a vector `x` whose bit `i` it is: a
    /// VCD writes the 1-bit elements of an unpacked array as `x[0]`, `x[1]`..., which read like
    /// bits, and they are merged into one vector. Returns the vector and the bit's position in
    /// its bit string (MSB first).
    fn slice(&self, path: &str) -> Option<(VarRef, usize)> {
        if self.vars.contains_key(path) {
            return None;
        }
        let (base, index) = path.strip_suffix(']')?.rsplit_once('[')?;
        let i: i64 = index.parse().ok()?;
        let v = *self.vars.get(base)?;
        let h = &self.hier;
        let len = h[v].length(h)? as i64;
        let (msb, lsb) = h[v].index().map(|x| (x.msb(), x.lsb())).unwrap_or((len - 1, 0));
        let off = if msb >= lsb { i - lsb } else { lsb - i };
        if off < 0 || off >= len || (msb - lsb).abs() + 1 != len {
            return None;
        }
        Some((v, (len - 1 - off) as usize))
    }

    /// Settled values of a slice at each time its bit changes, from the loaded vector.
    fn slice_history(&mut self, path: &str) -> Option<Vec<(u64, String)>> {
        let (_, pos) = self.slice(path)?;
        let base = path[..path.rfind('[')?].to_string();
        let sr = self.load(&base)?;
        let b = self.body.as_ref()?;
        let tt = b.time_table();
        let sig = b.get_signal(sr)?;
        let mut out: Vec<(u64, String)> = Vec::new();
        for (idx, v) in sig.iter_changes() {
            let time = tt[idx as usize];
            let b = bits(v);
            let bit = b.get(pos..pos + 1).unwrap_or("x").to_string();
            // Delta cycles: the last value at a time step is the settled one.
            if out.last().is_some_and(|(t, _)| *t == time) {
                out.pop();
            }
            if out.last().is_some_and(|(_, prev)| *prev == bit) {
                continue;
            }
            out.push((time, bit));
        }
        Some(out)
    }

    /// Values of many variables at `time`. Signals already loaded answer from memory; for the
    /// others, an FST file is read only around `time` (its section holds the values at its start),
    /// which costs a fraction of loading their histories. Other formats load the signals.
    pub fn values_at(&mut self, paths: &[&str], time: u64) -> Vec<Option<String>> {
        if paths.iter().any(|p| self.slice(p).is_some()) {
            let plain: Vec<&str> = paths.iter().copied().filter(|p| self.slice(p).is_none()).collect();
            let mut values = self.values_at(&plain, time).into_iter();
            return paths
                .iter()
                .map(|p| if self.slice(p).is_some() { self.value_at(p, time) } else { values.next().flatten() })
                .collect();
        }
        let refs: Vec<Option<SignalRef>> = paths.iter().map(|p| self.signal_ref(p)).collect();
        let mut wanted: Vec<SignalRef> =
            refs.iter().flatten().copied().filter(|sr| !self.loaded(*sr)).collect();
        wanted.sort();
        wanted.dedup();
        let streamed = if wanted.is_empty() { Some(HashMap::new()) } else { self.fst_values_at(&wanted, time) };
        let Some(streamed) = streamed else {
            self.load_many(paths);
            return paths.iter().map(|p| self.value_at(p, time)).collect();
        };
        paths
            .iter()
            .zip(&refs)
            .map(|(p, sr)| match streamed.get(&(*sr)?) {
                Some(v) => v.clone(),
                None => self.value_at(p, time),
            })
            .collect()
    }

    /// `None` when the file is not FST or cannot be read this way.
    fn fst_values_at(&mut self, refs: &[SignalRef], time: u64) -> Option<HashMap<SignalRef, Option<String>>> {
        // Values hold after the last time step; no section covers later times.
        let time = time.min(self.end_time());
        let reader = self.open_fst()?;
        // Latest value of each requested handle, by handle index.
        let mut slot: HashMap<usize, usize> = HashMap::new();
        for (i, sr) in refs.iter().enumerate() {
            slot.insert(sr.index(), i);
        }
        let mut last: Vec<Option<Vec<u8>>> = vec![None; refs.len()];
        let handles = refs.iter().map(|sr| fst_reader::FstSignalHandle::from_index(sr.index())).collect();
        let filter = fst_reader::FstFilter::new(time, time, handles);
        let res = reader.read_signals(&filter, |t, h, v| {
            if t <= time {
                if let (Some(&i), fst_reader::FstSignalValue::String(b)) = (slot.get(&h.get_index()), v) {
                    let buf = last[i].get_or_insert_with(Vec::new);
                    buf.clear();
                    buf.extend_from_slice(b);
                }
            }
            Ok::<(), ()>(())
        });
        if res.is_err() {
            // A damaged or still-growing file: let the caller load the signals instead.
            self.fst = None;
            return None;
        }
        Some(
            refs.iter()
                .zip(last)
                .map(|(sr, b)| (*sr, b.map(|b| String::from_utf8_lossy(&b).to_ascii_lowercase())))
                .collect(),
        )
    }

    /// Changes in `[t0, t1]` for drawing, starting with the value in effect at `t0`. Changes less
    /// than `min_dt` apart are collapsed into one `dense` entry followed by the value the run settles
    /// to, so a window holds at most about `2 * (t1 - t0) / min_dt` entries whatever the activity.
    pub fn window(&mut self, path: &str, t0: u64, t1: u64, min_dt: u64) -> Option<Vec<Change>> {
        if self.slice(path).is_some() {
            let mut d = Decimator::new(t0, min_dt);
            for (t, b) in self.slice_history(path)?.iter().take_while(|(t, _)| *t <= t1) {
                d.change(*t, b.as_bytes());
            }
            return Some(d.finish());
        }
        let sr = self.signal_ref(path)?;
        // Not loaded: an FST file is scanned over the window without keeping the history.
        if !self.loaded(sr) {
            if let Some(w) = self.fst_window(sr, t0, t1, min_dt) {
                return Some(w);
            }
        }
        self.window_loaded(path, t0, t1, min_dt)
    }

    fn loaded(&self, sr: SignalRef) -> bool {
        self.body.as_ref().is_some_and(|b| b.get_signal(sr).is_some())
    }

    /// The body, read now if it was not (an FST's, on the first whole load).
    fn body_mut(&mut self) -> Option<&mut simple::Waveform> {
        if self.body.is_none() {
            self.body = simple::read(&self.path).ok();
        }
        self.body.as_mut()
    }

    fn open_fst(&mut self) -> Option<&mut crate::search::Reader> {
        if self.fst.is_none() && self.is_fst {
            self.fst = crate::search::open_reader(&self.path);
        }
        self.fst.as_mut()
    }

    /// [`Self::window`] for a signal that is not loaded, from one scan of the FST sections that
    /// cover the window.
    fn fst_window(&mut self, sr: SignalRef, t0: u64, t1: u64, min_dt: u64) -> Option<Vec<Change>> {
        let sig = self.search_sig(sr)?;
        let res = crate::search::window(self.open_fst()?, sig, t0, t1, min_dt, &mut |_| false);
        match res {
            Ok(w) => Some(w),
            Err(_) => {
                self.fst = None;
                None
            }
        }
    }

    fn window_loaded(&mut self, path: &str, t0: u64, t1: u64, min_dt: u64) -> Option<Vec<Change>> {
        let sr = self.load(path)?;
        let b = self.body.as_ref()?;
        let tt = b.time_table();
        let sig = b.get_signal(sr)?;
        let ti = sig.time_indices();
        let time_of = |k: usize| tt[ti[k] as usize];
        // Index of the first change after `t`.
        let after = |t: u64| ti.partition_point(|&i| tt[i as usize] <= t);
        let value = |k: usize| {
            let off = sig.get_offset(ti[k])?;
            // With delta cycles, the last value at a time step is the settled one.
            Some(bits(sig.get_value_at(&off, off.elements - 1)))
        };
        let mut d = Decimator::new(t0, min_dt);
        let mut k = after(t0).saturating_sub(1);
        while k < ti.len() && time_of(k) <= t1 {
            let t = time_of(k);
            d.change(t, value(k)?.as_bytes());
            // Only a bucket's first and last changes count: skip to the last.
            let last = after(d.bucket_end(t).min(t1)).saturating_sub(1);
            if t > t0 && last > k {
                d.change(time_of(last), value(last)?.as_bytes());
                k = last + 1;
            } else {
                k += 1;
            }
        }
        Some(d.finish())
    }

    /// Value at `time` (the last change at or before it).
    pub fn value_at(&mut self, path: &str, time: u64) -> Option<String> {
        if self.slice(path).is_some() {
            let h = self.slice_history(path)?;
            let k = h.partition_point(|(t, _)| *t <= time);
            return (k > 0).then(|| h[k - 1].1.clone());
        }
        let sr = self.signal_ref(path)?;
        if !self.loaded(sr) {
            if let Some(mut v) = self.fst_values_at(&[sr], time) {
                return v.remove(&sr).flatten();
            }
        }
        let sr = self.load(path)?;
        let b = self.body.as_ref()?;
        let tt = b.time_table();
        let idx = match tt.binary_search(&time) {
            Ok(i) => i,
            Err(0) => return None,
            Err(i) => i - 1,
        } as TimeTableIdx;
        let sig = b.get_signal(sr)?;
        let off = sig.get_offset(idx)?;
        // With delta cycles, the last value at a time step is the settled one.
        Some(bits(sig.get_value_at(&off, off.elements - 1)))
    }

    /// Time of the nearest change strictly after (or before) `t`. A signal that is not loaded is
    /// searched in the FST sections near `t` only.
    pub fn next_change(&mut self, path: &str, t: u64, forward: bool) -> Option<u64> {
        if self.slice(path).is_some() {
            let h = self.slice_history(path)?;
            return if forward {
                h.iter().map(|c| c.0).find(|&x| x > t)
            } else {
                h.iter().map(|c| c.0).filter(|&x| x < t).last()
            };
        }
        let sr = self.signal_ref(path)?;
        if !self.loaded(sr) {
            if let Some(found) = self.fst_next_change(sr, t, forward) {
                return found;
            }
        }
        let sr = self.load(path)?;
        let b = self.body.as_ref()?;
        let tt = b.time_table();
        let ti = b.get_signal(sr)?.time_indices();
        let time_of = |k: usize| tt[ti[k] as usize];
        if forward {
            let k = ti.partition_point(|&i| tt[i as usize] <= t);
            (k < ti.len()).then(|| time_of(k))
        } else {
            let k = ti.partition_point(|&i| tt[i as usize] < t);
            (k > 0).then(|| time_of(k - 1))
        }
    }

    /// First change after `t` whose value satisfies `pred` (wrapping around to the start).
    pub fn find(&mut self, path: &str, t: u64, pred: impl Fn(&str) -> bool) -> Option<u64> {
        if self.slice(path).is_some() {
            let h = self.slice_history(path)?;
            let hits = || h.iter().filter(|(_, b)| pred(b)).map(|c| c.0);
            return hits().find(|&x| x > t).or_else(|| hits().next());
        }
        let sr = self.signal_ref(path)?;
        if !self.loaded(sr) {
            if let Some(found) = self.fst_find(sr, t, &pred) {
                return found;
            }
        }
        let sr = self.load(path)?;
        let b = self.body.as_ref()?;
        let tt = b.time_table();
        let sig = b.get_signal(sr)?;
        let mut first = None;
        for (idx, v) in sig.iter_changes() {
            let time = tt[idx as usize];
            if pred(&bits(v)) {
                if time > t {
                    return Some(time);
                }
                first.get_or_insert(time);
            }
        }
        first
    }

    /// The signal as the FST search functions see it: `None` if the file is not FST.
    pub(crate) fn search_sig(&self, sr: SignalRef) -> Option<crate::search::Sig> {
        if !self.is_fst {
            return None;
        }
        Some(crate::search::Sig { idx: sr.index(), start: self.start, end: self.end })
    }

    /// A signal of the file that is not loaded: searches read it from the file.
    pub(crate) fn unloaded(&self, path: &str) -> Option<SignalRef> {
        if self.slice(path).is_some() {
            return None;
        }
        self.signal_ref(path).filter(|sr| !self.loaded(*sr))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// `Some(answer)` from the FST file, `None` to fall back to loading the signal.
    fn fst_next_change(&mut self, sr: SignalRef, t: u64, forward: bool) -> Option<Option<u64>> {
        let sig = self.search_sig(sr)?;
        let res = crate::search::next_change(self.open_fst()?, sig, t, forward, &mut |_| false);
        self.answer(res)
    }

    fn fst_find(&mut self, sr: SignalRef, t: u64, pred: &impl Fn(&str) -> bool) -> Option<Option<u64>> {
        let sig = self.search_sig(sr)?;
        let res = crate::search::find(self.open_fst()?, sig, t, pred, &mut |_| false);
        self.answer(res)
    }

    fn answer(&mut self, res: std::result::Result<Option<u64>, crate::search::Stop>) -> Option<Option<u64>> {
        match res {
            Ok(found) => Some(found),
            Err(_) => {
                // A damaged or still-growing file: let the caller load the signal instead.
                self.fst = None;
                None
            }
        }
    }

    /// All changes in `[t0, t1]`, plus the value in effect at `t0`.
    pub fn changes(&mut self, path: &str, t0: u64, t1: u64) -> Option<Vec<Change>> {
        if self.slice(path).is_some() {
            let mut out: Vec<Change> = Vec::new();
            for (time, b) in self.slice_history(path)? {
                if time > t1 {
                    break;
                }
                if time <= t0 {
                    out.clear();
                }
                out.push(Change { time: time.max(t0), bits: b, dense: false });
            }
            return Some(out);
        }
        let sr = self.load(path)?;
        let b = self.body.as_ref()?;
        let tt = b.time_table();
        let sig = b.get_signal(sr)?;
        let mut out: Vec<Change> = Vec::new();
        for (idx, val) in sig.iter_changes() {
            let time = tt[idx as usize];
            if time > t1 {
                break;
            }
            let c = Change { time: time.max(t0), bits: bits(val), dense: false };
            if time <= t0 {
                out.clear();
            }
            out.push(c);
        }
        Some(out)
    }
}

fn bits(v: SignalValueRef<'_>) -> String {
    match v {
        SignalValueRef::Real(r) => r.to_string(),
        SignalValueRef::String(s) => s.to_string(),
        other => other.to_bit_string().unwrap_or_default(),
    }
}

/// Builds the entries of [`Waveform::window`] from changes in time order. Time after `t0` is cut
/// into buckets of `min_dt` (one pixel); a bucket with changes at more than one time becomes one
/// dense entry followed by the value it settles to, so a window holds at most two entries per
/// pixel. The first bucket starts with the value in effect at `t0`.
///
/// Buckets depend on nothing but their own changes, so a window can be built in parts, each from
/// a bucket boundary on ([`Self::part`]), and the parts joined.
pub(crate) struct Decimator {
    t0: u64,
    min_dt: u64,
    /// For a part: changes before this time belong to the parts before.
    from: Option<u64>,
    out: Vec<Change>,
    run: Option<Run>,
    /// Value in effect at `t0` (time and value), until a later change.
    before: Option<(u64, Vec<u8>)>,
}

/// The changes of one bucket so far.
struct Run {
    bucket: u64,
    /// First time and the settled value then (the last delta of that time step).
    first_t: u64,
    first: String,
    last_t: u64,
    last: Vec<u8>,
}

impl Decimator {
    pub(crate) fn new(t0: u64, min_dt: u64) -> Self {
        Decimator { t0, min_dt: min_dt.max(1), from: None, out: Vec::new(), run: None, before: None }
    }

    /// The part of the window of `t0` and `min_dt` from `from`, a bucket boundary after `t0`.
    pub(crate) fn part(t0: u64, min_dt: u64, from: u64) -> Self {
        Decimator { from: Some(from), ..Self::new(t0, min_dt) }
    }

    /// The grid of buckets: from `t0`, `min_dt` wide.
    pub(crate) fn grid(&self) -> (u64, u64) {
        (self.t0, self.min_dt)
    }

    /// Where the bucket holding `t` ends (its last time).
    pub(crate) fn bucket_end(&self, t: u64) -> u64 {
        if t <= self.t0 {
            return self.t0 + self.min_dt - 1;
        }
        self.t0 + ((t - self.t0) / self.min_dt + 1) * self.min_dt - 1
    }

    pub(crate) fn change(&mut self, t: u64, b: &[u8]) {
        if let Some(from) = self.from {
            if t < from {
                return;
            }
        } else if t <= self.t0 {
            let v = self.before.get_or_insert((t, Vec::new()));
            v.0 = t;
            v.1.clear();
            v.1.extend_from_slice(b);
            return;
        }
        self.take_before();
        let bucket = (t - self.t0) / self.min_dt;
        match &mut self.run {
            Some(r) if r.bucket == bucket => {
                if t == r.first_t {
                    r.first = text(b);
                }
                r.last_t = t;
                r.last.clear();
                r.last.extend_from_slice(b);
            }
            _ => {
                self.flush_run();
                self.run = Some(Run { bucket, first_t: t, first: text(b), last_t: t, last: b.to_vec() });
            }
        }
    }

    /// The value in effect at `t0` opens the first bucket.
    fn take_before(&mut self) {
        if let Some((t, v)) = self.before.take() {
            self.run = Some(Run { bucket: 0, first_t: t, first: text(&v), last_t: t, last: v });
        }
    }

    fn flush_run(&mut self) {
        let Some(r) = self.run.take() else { return };
        let dense = r.last_t != r.first_t;
        self.out.push(Change { time: r.first_t.max(self.t0), bits: r.first, dense });
        if dense {
            self.out.push(Change { time: r.last_t.max(self.t0), bits: text(&r.last), dense: false });
        }
    }

    pub(crate) fn finish(mut self) -> Vec<Change> {
        self.take_before();
        self.flush_run();
        self.out
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).to_ascii_lowercase()
}
