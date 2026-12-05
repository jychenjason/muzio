//! Reads of an FST file that need neither the Session nor the signal's loaded history: edge and
//! value search, and the window of a track. Over a large file they can run on a thread of their
//! own ([`SearchJob`], [`crate::session::TrackJob`]) and be cancelled through a [`Control`].
use crate::design::{DesignDb, TypeId};
use crate::value::{self, Radix};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

pub(crate) type Reader = fst_reader::FstReader<BufReader<File>>;

/// `None` when the file is not FST.
pub(crate) fn open_reader(path: &Path) -> Option<Reader> {
    let mut input = BufReader::new(File::open(path).ok()?);
    if !fst_reader::is_fst_file(&mut input) {
        return None;
    }
    fst_reader::FstReader::open(input).ok()
}

/// A signal of an FST file: its handle index, and the file's first and last time.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sig {
    pub idx: usize,
    pub start: u64,
    pub end: u64,
}

#[derive(Debug)]
pub(crate) enum Stop {
    /// The hook asked to stop.
    Aborted,
    /// The file could not be read this way (damaged, or still being written).
    Unreadable,
}

/// Called now and then with the share of the search done (0 to 1); returns true to abort.
pub(crate) type Hook<'a> = &'a mut dyn FnMut(f64) -> bool;

/// Calls `f` with the changes of `sig` in `[t0, t1]`, in time order, until it returns true. The
/// first section read starts with a frame that repeats the values in effect, so a value counts
/// as a change only if it differs from the one before it, or at the file's start. `at` sees the
/// time of the values read now and then and returns true to abort.
fn scan(
    r: &mut Reader,
    sig: Sig,
    t0: u64,
    t1: u64,
    at: &mut dyn FnMut(u64) -> bool,
    mut f: impl FnMut(u64, &[u8]) -> bool,
) -> Result<(), Stop> {
    let t1 = t1.min(sig.end);
    if t0 > t1 {
        return Ok(());
    }
    let (mut prev, mut have, mut found, mut aborted, mut n) = (Vec::new(), false, false, false, 0u32);
    let filter = fst_reader::FstFilter::new(t0, t1, vec![fst_reader::FstSignalHandle::from_index(sig.idx)]);
    let res = r.read_signals(&filter, |t, _, v| {
        let fst_reader::FstSignalValue::String(b) = v else { return Ok(()) };
        if t > t1 {
            return Ok(());
        }
        // Checked at the first value read, then every 4096.
        n = n.wrapping_add(1);
        if n % 4096 == 1 && at(t) {
            aborted = true;
            return Err(());
        }
        let change = t == sig.start || (have && b != prev.as_slice());
        prev.clear();
        prev.extend_from_slice(b);
        have = true;
        if change && f(t, b) {
            found = true;
            return Err(());
        }
        Ok(())
    });
    match res {
        _ if aborted => Err(Stop::Aborted),
        Err(_) if !found => Err(Stop::Unreadable),
        _ => Ok(()),
    }
}

fn share(done: u64, total: u64) -> f64 {
    if total == 0 { 1.0 } else { (done as f64 / total as f64).clamp(0.0, 1.0) }
}

/// The entries of a track window (see [`crate::Waveform::window`]) read from the file.
pub(crate) fn window(r: &mut Reader, sig: Sig, t0: u64, t1: u64, min_dt: u64, hook: Hook) -> Result<Vec<crate::wave::Change>, Stop> {
    Ok(windows(r, &[sig], t0, t1, min_dt, hook)?.pop().unwrap_or_default())
}

/// [`window`] for many signals, in one pass over the file; one entry list per signal, in order.
pub(crate) fn windows(r: &mut Reader, sigs: &[Sig], t0: u64, t1: u64, min_dt: u64, hook: Hook) -> Result<Vec<Vec<crate::wave::Change>>, Stop> {
    let Some(end) = sigs.iter().map(|s| s.end).max() else { return Ok(vec![]) };
    if t0 > end {
        return Ok(vec![vec![]; sigs.len()]);
    }
    let t1 = t1.min(end);
    // One decimator per handle; a handle asked for twice is read once.
    let mut slot: HashMap<usize, usize> = HashMap::new();
    for s in sigs {
        let n = slot.len();
        slot.entry(s.idx).or_insert(n);
    }
    let mut dec: Vec<_> = (0..slot.len()).map(|_| crate::wave::Decimator::new(t0, min_dt)).collect();
    let mut handles: Vec<(usize, usize)> = slot.iter().map(|(h, i)| (*i, *h)).collect();
    handles.sort_unstable();
    let handles = handles.into_iter().map(|(_, h)| fst_reader::FstSignalHandle::from_index(h)).collect();
    let (mut n, mut aborted) = (0u32, false);
    let filter = fst_reader::FstFilter::new(t0, t1, handles);
    let res = r.read_signals(&filter, |t, h, v| {
        n = n.wrapping_add(1);
        if n % 4096 == 1 && hook(share(t.saturating_sub(t0), t1 - t0)) {
            aborted = true;
            return Err(());
        }
        if let (fst_reader::FstSignalValue::String(b), Some(&i)) = (v, slot.get(&h.get_index())) {
            if t <= t1 {
                dec[i].change(t, b);
            }
        }
        Ok(())
    });
    match res {
        _ if aborted => Err(Stop::Aborted),
        Err(_) => Err(Stop::Unreadable),
        Ok(()) => {
            let out: Vec<Vec<crate::wave::Change>> = dec.into_iter().map(|d| d.finish()).collect();
            Ok(sigs.iter().map(|s| out[slot[&s.idx]].clone()).collect())
        }
    }
}

/// Time of the nearest change strictly after (or before) `t`.
pub(crate) fn next_change(r: &mut Reader, sig: Sig, t: u64, forward: bool, hook: Hook) -> Result<Option<u64>, Stop> {
    if forward {
        let mut found = None;
        let total = sig.end.saturating_sub(t);
        scan(r, sig, t, u64::MAX, &mut |at| hook(share(at.saturating_sub(t), total)), |time, _| {
            if time > t {
                found = Some(time);
            }
            found.is_some()
        })?;
        return Ok(found);
    }
    // Backward: the last change before `t`, in a window that doubles until one is found.
    if t == 0 {
        return Ok(None);
    }
    let mut span = (sig.end / 4096).max(1);
    loop {
        let lo = t.saturating_sub(span);
        let mut found = None;
        // Progress: how much of the time before `t` the windows have covered.
        scan(r, sig, lo, t - 1, &mut |at| hook(share(t - lo.min(at), t)), |time, _| {
            found = Some(time);
            false
        })?;
        if found.is_some() || lo == 0 {
            return Ok(found);
        }
        if hook(share(t - lo, t)) {
            return Err(Stop::Aborted);
        }
        span = span.saturating_mul(2);
    }
}

/// First change after `t` whose value satisfies `pred`, wrapping around to the start.
pub(crate) fn find(r: &mut Reader, sig: Sig, t: u64, pred: &dyn Fn(&str) -> bool, hook: Hook) -> Result<Option<u64>, Stop> {
    let matches = |b: &[u8]| match std::str::from_utf8(b) {
        Ok(v) if !v.bytes().any(|c| c.is_ascii_uppercase()) => pred(v),
        _ => pred(&String::from_utf8_lossy(b).to_ascii_lowercase()),
    };
    let total = sig.end.max(1);
    let mut found = None;
    scan(r, sig, t, u64::MAX, &mut |at| hook(share(at.saturating_sub(t), total)), |time, b| {
        if time > t && matches(b) {
            found = Some(time);
        }
        found.is_some()
    })?;
    if found.is_none() {
        // Wrap around: the first match from the start.
        let before = sig.end.saturating_sub(t);
        scan(r, sig, 0, t, &mut |at| hook(share(before + at, total)), |time, b| {
            if matches(b) {
                found = Some(time);
            }
            found.is_some()
        })?;
    }
    Ok(found)
}

/// Whether a value, displayed in `radix` with the Signal's type, reads `text` (case ignored).
/// Signals repeat values, so each distinct one is formatted once (a bounded cache).
pub(crate) fn value_matcher<'a>(db: &'a DesignDb, type_id: Option<TypeId>, text: &str, radix: Radix) -> impl Fn(&str) -> bool + 'a {
    let want = text.trim().to_lowercase();
    let seen = RefCell::new(HashMap::<String, bool>::new());
    move |bits: &str| {
        if let Some(m) = seen.borrow().get(bits) {
            return *m;
        }
        let m = value::format(bits, radix, db, type_id).to_lowercase() == want;
        let mut seen = seen.borrow_mut();
        if seen.len() < 1 << 16 {
            seen.insert(bits.to_string(), m);
        }
        m
    }
}

/// What to search for, from a time.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Query {
    /// The nearest change after (or before) the time.
    Edge { forward: bool },
    /// The next change to a value that reads `text` in `radix`.
    Value { text: String, radix: Radix },
}

/// Shared between a running [`SearchJob`] and whoever may cancel it or show its progress.
#[derive(Debug, Default)]
pub struct Control {
    cancel: AtomicBool,
    done: AtomicU64,
}

impl Control {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Share of the work done, 0 to 1.
    pub fn progress(&self) -> f64 {
        f64::from_bits(self.done.load(Ordering::Relaxed))
    }

    /// The hook a job passes to the reads: records progress, says whether to stop.
    pub(crate) fn hook(&self) -> impl FnMut(f64) -> bool + '_ {
        |done: f64| {
            self.done.store(done.to_bits(), Ordering::Relaxed);
            self.is_cancelled()
        }
    }

    /// Records the share done without asking whether to stop.
    pub(crate) fn report(&self, done: f64) {
        self.done.store(done.to_bits(), Ordering::Relaxed);
    }

    pub(crate) fn finished(&self) {
        self.done.store(1f64.to_bits(), Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

/// The outcome of starting a search: answered at once (the signal is in memory, or the file is
/// not FST), or a job to run.
pub enum Search {
    Done(Option<u64>),
    Job(SearchJob),
}

/// A search that needs no Session: it reads the Waveform File through a reader of its own.
pub struct SearchJob {
    pub(crate) path: PathBuf,
    pub(crate) sig: Sig,
    pub(crate) t: u64,
    pub(crate) query: Query,
    pub(crate) db: Arc<DesignDb>,
    pub(crate) type_id: Option<TypeId>,
}

impl SearchJob {
    /// Runs the search; `Ok(None)` when nothing is found (or the file cannot be read).
    pub fn run(&self, ctl: &Control) -> Result<Option<u64>, Cancelled> {
        let Some(mut r) = open_reader(&self.path) else { return Ok(None) };
        let mut hook = ctl.hook();
        if ctl.is_cancelled() {
            return Err(Cancelled);
        }
        let res = match &self.query {
            Query::Edge { forward } => next_change(&mut r, self.sig, self.t, *forward, &mut hook),
            Query::Value { text, radix } => {
                let m = value_matcher(&self.db, self.type_id, text, *radix);
                find(&mut r, self.sig, self.t, &m, &mut hook)
            }
        };
        match res {
            Ok(found) => {
                ctl.finished();
                Ok(found)
            }
            Err(Stop::Aborted) => Err(Cancelled),
            Err(Stop::Unreadable) => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn golden() -> (Reader, Sig) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../golden/basic/sim.fst");
        let w = crate::Waveform::open(&path).unwrap();
        let sr = w.unloaded("tb_top.clk").unwrap();
        (open_reader(&path).unwrap(), w.search_sig(sr).unwrap())
    }

    #[test]
    fn a_hook_that_returns_true_aborts_the_scan() {
        let (mut r, sig) = golden();
        assert!(matches!(next_change(&mut r, sig, 0, true, &mut |_| true), Err(Stop::Aborted)));
        assert!(matches!(find(&mut r, sig, 0, &|_| false, &mut |_| true), Err(Stop::Aborted)));
        // Backward too.
        let end = sig.end;
        assert!(matches!(next_change(&mut r, sig, end, false, &mut |_| true), Err(Stop::Aborted)));
    }

    #[test]
    fn progress_is_reported_and_grows() {
        let (mut r, sig) = golden();
        let mut seen = Vec::new();
        find(&mut r, sig, 0, &|_| false, &mut |d| {
            seen.push(d);
            false
        })
        .unwrap();
        assert!(!seen.is_empty());
        assert!(seen.iter().all(|d| (0.0..=1.0).contains(d)), "{seen:?}");
    }
}
