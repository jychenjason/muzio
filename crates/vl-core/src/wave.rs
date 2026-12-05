//! Waveform File access (VCD / FST) through `wellen`.
use crate::Result;
use std::collections::HashMap;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use wellen::{simple, SignalRef, SignalValueRef, TimeTableIdx, VarRef};

pub struct Waveform {
    inner: simple::Waveform,
    vars: HashMap<String, VarRef>,
    /// Variable paths in file order.
    order: Vec<String>,
    path: PathBuf,
    /// Second reader of an FST file, for values at a time without loading whole histories.
    fst: Option<fst_reader::FstReader<BufReader<std::fs::File>>>,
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
        let inner = simple::read(path.as_ref())?;
        let h = inner.hierarchy();
        let mut vars = HashMap::new();
        let mut order = Vec::new();
        for v in h.all_vars() {
            let name = h[v].full_name(h);
            if vars.insert(name.clone(), v).is_none() {
                order.push(name);
            }
        }
        Ok(Self { inner, vars, order, path: path.as_ref().to_path_buf(), fst: None })
    }

    pub fn var_paths(&self) -> impl Iterator<Item = &str> {
        self.order.iter().map(String::as_str)
    }

    /// Timescale of one time unit, in femtoseconds.
    pub fn timescale_fs(&self) -> u64 {
        use wellen::TimescaleUnit::*;
        let Some(ts) = self.inner.hierarchy().timescale() else { return 1_000 };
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
        self.inner.time_table().last().copied().unwrap_or(0)
    }

    fn load(&mut self, path: &str) -> Option<wellen::SignalRef> {
        let v = *self.vars.get(path)?;
        let sr = self.inner.hierarchy()[v].signal_ref();
        // wellen re-reads the file even for an empty request: only ask for what is missing.
        if self.inner.get_signal(sr).is_none() {
            self.inner.load_signals(&[sr]);
        }
        Some(sr)
    }

    /// Loads all of `paths` in one multi-threaded pass over the file.
    pub fn load_many(&mut self, paths: &[&str]) {
        let h = self.inner.hierarchy();
        let mut missing: Vec<_> = paths
            .iter()
            .filter_map(|p| self.vars.get(*p).map(|v| h[*v].signal_ref()))
            .filter(|sr| self.inner.get_signal(*sr).is_none())
            .collect();
        missing.sort();
        missing.dedup();
        if !missing.is_empty() {
            self.inner.load_signals_multi_threaded(&missing);
        }
    }

    fn signal_ref(&self, path: &str) -> Option<SignalRef> {
        Some(self.inner.hierarchy()[*self.vars.get(path)?].signal_ref())
    }

    /// Values of many variables at `time`. Signals already loaded answer from memory; for the
    /// others, an FST file is read only around `time` (its section holds the values at its start),
    /// which costs a fraction of loading their histories. Other formats load the signals.
    pub fn values_at(&mut self, paths: &[&str], time: u64) -> Vec<Option<String>> {
        let refs: Vec<Option<SignalRef>> = paths.iter().map(|p| self.signal_ref(p)).collect();
        let mut wanted: Vec<SignalRef> =
            refs.iter().flatten().copied().filter(|sr| self.inner.get_signal(*sr).is_none()).collect();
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
        let sr = self.signal_ref(path)?;
        // Not loaded: an FST file is scanned over the window without keeping the history.
        if self.inner.get_signal(sr).is_none() {
            if let Some(w) = self.fst_window(sr, t0, t1, min_dt) {
                return Some(w);
            }
        }
        self.window_loaded(path, t0, t1, min_dt)
    }

    fn open_fst(&mut self) -> Option<&mut fst_reader::FstReader<BufReader<std::fs::File>>> {
        if self.fst.is_none() {
            let f = std::fs::File::open(&self.path).ok()?;
            let mut input = BufReader::new(f);
            if !fst_reader::is_fst_file(&mut input) {
                return None;
            }
            self.fst = Some(fst_reader::FstReader::open(input).ok()?);
        }
        self.fst.as_mut()
    }

    /// [`Self::window`] for a signal that is not loaded, from one scan of the FST sections that
    /// cover the window.
    fn fst_window(&mut self, sr: SignalRef, t0: u64, t1: u64, min_dt: u64) -> Option<Vec<Change>> {
        let end = self.end_time();
        if t0 > end {
            return Some(vec![]);
        }
        let t1 = t1.min(end);
        let reader = self.open_fst()?;
        let mut d = Decimator { t0, min_dt: min_dt.max(1), ..Default::default() };
        let filter = fst_reader::FstFilter::new(t0, t1, vec![fst_reader::FstSignalHandle::from_index(sr.index())]);
        let res = reader.read_signals(&filter, |t, _, v| {
            if let fst_reader::FstSignalValue::String(b) = v {
                if t <= t1 {
                    d.change(t, b);
                }
            }
            Ok::<(), ()>(())
        });
        if res.is_err() {
            self.fst = None;
            return None;
        }
        Some(d.finish())
    }

    fn window_loaded(&mut self, path: &str, t0: u64, t1: u64, min_dt: u64) -> Option<Vec<Change>> {
        let sr = self.load(path)?;
        let tt = self.inner.time_table();
        let sig = self.inner.get_signal(sr)?;
        let ti = sig.time_indices();
        let time_of = |k: usize| tt[ti[k] as usize];
        // Index of the first change after `t`.
        let after = |t: u64| ti.partition_point(|&i| tt[i as usize] <= t);
        let value = |k: usize| {
            let off = sig.get_offset(ti[k])?;
            // With delta cycles, the last value at a time step is the settled one.
            Some(bits(sig.get_value_at(&off, off.elements - 1)))
        };
        let mut out = Vec::new();
        let mut k = after(t0).saturating_sub(1);
        if ti.is_empty() || time_of(k) > t1 {
            return Some(out);
        }
        while k < ti.len() && time_of(k) <= t1 {
            let t = time_of(k);
            let next = after(t);
            // Changes past the window do not count.
            let dense_end = after((t + min_dt.max(1) - 1).min(t1));
            let dense = min_dt > 1 && dense_end > next;
            out.push(Change { time: t.max(t0), bits: value(k)?, dense });
            if dense {
                // The band ends at the run's last change; its value holds from there.
                let last = dense_end - 1;
                out.push(Change { time: time_of(last).max(t0), bits: value(last)?, dense: false });
                k = dense_end;
            } else {
                k = next;
            }
        }
        Some(out)
    }

    /// Value at `time` (the last change at or before it).
    pub fn value_at(&mut self, path: &str, time: u64) -> Option<String> {
        let sr = self.load(path)?;
        let tt = self.inner.time_table();
        let idx = match tt.binary_search(&time) {
            Ok(i) => i,
            Err(0) => return None,
            Err(i) => i - 1,
        } as TimeTableIdx;
        let sig = self.inner.get_signal(sr)?;
        let off = sig.get_offset(idx)?;
        // With delta cycles, the last value at a time step is the settled one.
        Some(bits(sig.get_value_at(&off, off.elements - 1)))
    }

    /// Time of the nearest change strictly after (or before) `t`. A signal that is not loaded is
    /// searched in the FST sections near `t` only.
    pub fn next_change(&mut self, path: &str, t: u64, forward: bool) -> Option<u64> {
        let sr = self.signal_ref(path)?;
        if self.inner.get_signal(sr).is_none() {
            if let Some(found) = self.fst_next_change(sr, t, forward) {
                return found;
            }
        }
        let sr = self.load(path)?;
        let tt = self.inner.time_table();
        let ti = self.inner.get_signal(sr)?.time_indices();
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
        let sr = self.signal_ref(path)?;
        if self.inner.get_signal(sr).is_none() {
            if let Some(found) = self.fst_find(sr, t, &pred) {
                return found;
            }
        }
        let sr = self.load(path)?;
        let tt = self.inner.time_table();
        let sig = self.inner.get_signal(sr)?;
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

    /// The changes of `sr` in `[t0, t1]` from the FST file, in time order, until `f` returns true.
    /// The first section read starts with a frame that repeats the values in effect, so a value
    /// counts as a change only if it differs from the one before it, or at the file's start.
    /// `None` when the file is not FST or cannot be read this way.
    fn fst_scan(&mut self, sr: SignalRef, t0: u64, t1: u64, mut f: impl FnMut(u64, &[u8]) -> bool) -> Option<()> {
        let start = self.inner.time_table().first().copied().unwrap_or(0);
        let t1 = t1.min(self.end_time());
        if t0 > t1 {
            return Some(());
        }
        let reader = self.open_fst()?;
        let (mut prev, mut have, mut stopped) = (Vec::new(), false, false);
        let filter = fst_reader::FstFilter::new(t0, t1, vec![fst_reader::FstSignalHandle::from_index(sr.index())]);
        let res = reader.read_signals(&filter, |t, _, v| {
            let fst_reader::FstSignalValue::String(b) = v else { return Ok(()) };
            if t > t1 {
                return Ok(());
            }
            let change = t == start || (have && b != prev.as_slice());
            prev.clear();
            prev.extend_from_slice(b);
            have = true;
            if change && f(t, b) {
                stopped = true;
                return Err(());
            }
            Ok(())
        });
        if res.is_err() && !stopped {
            self.fst = None;
            return None;
        }
        Some(())
    }

    /// `Some(answer)` from the FST file, `None` to fall back to loading the signal.
    fn fst_next_change(&mut self, sr: SignalRef, t: u64, forward: bool) -> Option<Option<u64>> {
        if forward {
            let mut found = None;
            self.fst_scan(sr, t, u64::MAX, |time, _| {
                if time > t {
                    found = Some(time);
                }
                found.is_some()
            })?;
            return Some(found);
        }
        // Backward: the last change before `t`, in a window that doubles until one is found.
        if t == 0 {
            return Some(None);
        }
        let mut span = (self.end_time() / 4096).max(1);
        loop {
            let lo = t.saturating_sub(span);
            let mut found = None;
            self.fst_scan(sr, lo, t - 1, |time, _| {
                found = Some(time);
                false
            })?;
            if found.is_some() || lo == 0 {
                return Some(found);
            }
            span = span.saturating_mul(2);
        }
    }

    fn fst_find(&mut self, sr: SignalRef, t: u64, pred: &impl Fn(&str) -> bool) -> Option<Option<u64>> {
        let matches = |b: &[u8]| match std::str::from_utf8(b) {
            Ok(v) if !v.bytes().any(|c| c.is_ascii_uppercase()) => pred(v),
            _ => pred(&String::from_utf8_lossy(b).to_ascii_lowercase()),
        };
        let mut found = None;
        self.fst_scan(sr, t, u64::MAX, |time, b| {
            if time > t && matches(b) {
                found = Some(time);
            }
            found.is_some()
        })?;
        if found.is_none() {
            // Wrap around: the first match from the start.
            self.fst_scan(sr, 0, t, |time, b| {
                if matches(b) {
                    found = Some(time);
                }
                found.is_some()
            })?;
        }
        Some(found)
    }

    /// All changes in `[t0, t1]`, plus the value in effect at `t0`.
    pub fn changes(&mut self, path: &str, t0: u64, t1: u64) -> Option<Vec<Change>> {
        let sr = self.load(path)?;
        let tt = self.inner.time_table().to_vec();
        let sig = self.inner.get_signal(sr)?;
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

/// Builds the entries of [`Waveform::window`] from changes in time order: the value in effect at
/// `t0`, then each change, where changes closer than `min_dt` form one dense run followed by the
/// value it settles to.
#[derive(Default)]
struct Decimator {
    t0: u64,
    min_dt: u64,
    out: Vec<Change>,
    /// Current run: its first time, the settled value at that time, the last time and value.
    run: Option<(u64, String, u64, Vec<u8>)>,
    /// Value in effect at `t0`, before the window's changes start.
    before: Option<(u64, Vec<u8>)>,
}

impl Decimator {
    fn change(&mut self, t: u64, b: &[u8]) {
        if t <= self.t0 {
            let v = self.before.get_or_insert((t, Vec::new()));
            v.0 = t;
            v.1.clear();
            v.1.extend_from_slice(b);
            return;
        }
        self.flush_before();
        match &mut self.run {
            Some((start, first, last_t, last_v)) if t < *start + self.min_dt => {
                // Same time step (delta cycle): the first entry keeps the settled value.
                if t == *start {
                    *first = text(b);
                }
                *last_t = t;
                last_v.clear();
                last_v.extend_from_slice(b);
            }
            _ => {
                self.flush_run();
                self.run = Some((t, text(b), t, b.to_vec()));
            }
        }
    }

    fn flush_before(&mut self) {
        if let Some((t, v)) = self.before.take() {
            // The run is measured from the change's own time; it is drawn from `t0`.
            self.run = Some((t, text(&v), t, v));
        }
    }

    fn flush_run(&mut self) {
        let Some((start, first, last_t, last_v)) = self.run.take() else { return };
        let dense = last_t != start;
        self.out.push(Change { time: start.max(self.t0), bits: first, dense });
        if dense {
            self.out.push(Change { time: last_t.max(self.t0), bits: text(&last_v), dense: false });
        }
    }

    fn finish(mut self) -> Vec<Change> {
        self.flush_before();
        self.flush_run();
        self.out
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).to_ascii_lowercase()
}
