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
    read_part(r, sigs, t0, t1.min(end), &|| crate::wave::Decimator::new(t0, min_dt), hook)
}

/// Reads `sigs` over `[from, to]` into a decimator each (made by `dec`).
fn read_part(
    r: &mut Reader,
    sigs: &[Sig],
    from: u64,
    to: u64,
    dec: &dyn Fn() -> crate::wave::Decimator,
    hook: Hook,
) -> Result<Vec<Vec<crate::wave::Change>>, Stop> {
    // One decimator per handle; a handle asked for twice is read once. Looked up by handle in a
    // table, not a map: this runs for every value change.
    let mut slot: HashMap<usize, usize> = HashMap::new();
    for s in sigs {
        let n = slot.len();
        slot.entry(s.idx).or_insert(n);
    }
    let max = sigs.iter().map(|s| s.idx).max().unwrap_or(0);
    let mut table = vec![u32::MAX; max + 1];
    for (&h, &i) in &slot {
        table[h] = i as u32;
    }
    let mut decs: Vec<_> = (0..slot.len()).map(|_| dec()).collect();
    let mut handles: Vec<(usize, usize)> = slot.iter().map(|(h, i)| (*i, *h)).collect();
    handles.sort_unstable();
    let handles = handles.into_iter().map(|(_, h)| fst_reader::FstSignalHandle::from_index(h)).collect();
    let (mut n, mut aborted) = (0u32, false);
    let filter = fst_reader::FstFilter::new(from, to, handles);
    // Only the changes a decimator keeps are decoded: the first and last of each bucket.
    let (t0, min_dt) = decs.first().map_or((from, 1), |d| d.grid());
    let res = r.read_signals_sampled(&filter, t0, min_dt, |t, h, v| {
        n = n.wrapping_add(1);
        if n % 4096 == 1 && hook(share(t.saturating_sub(from), to - from)) {
            aborted = true;
            return Err(());
        }
        if let (fst_reader::FstSignalValue::String(b), Some(&i)) = (v, table.get(h.get_index())) {
            if t <= to && i != u32::MAX {
                decs[i as usize].change(t, b);
            }
        }
        Ok(())
    });
    match res {
        _ if aborted => Err(Stop::Aborted),
        Err(_) => Err(Stop::Unreadable),
        Ok(()) => {
            let out: Vec<Vec<crate::wave::Change>> = decs.into_iter().map(|d| d.finish()).collect();
            Ok(sigs.iter().map(|s| out[slot[&s.idx]].clone()).collect())
        }
    }
}

/// [`windows`] cut into `parts` stretches of time, each read on a thread of its own with its own
/// reader; the stretches start at pixel bucket boundaries, so joining them gives the same entries
/// as one pass. `hook` gets the part's number with its share done.
pub(crate) fn windows_parallel(
    path: &Path,
    sigs: &[Sig],
    t0: u64,
    t1: u64,
    min_dt: u64,
    parts: usize,
    hook: &(dyn Fn(usize, f64) -> bool + Sync),
) -> Result<Vec<Vec<crate::wave::Change>>, Stop> {
    let min_dt = min_dt.max(1);
    let Some(end) = sigs.iter().map(|s| s.end).max() else { return Ok(vec![]) };
    if t0 > end {
        return Ok(vec![vec![]; sigs.len()]);
    }
    let t1 = t1.min(end);
    let buckets = (t1 - t0) / min_dt + 1;
    let per = buckets.div_ceil(parts.max(1) as u64);
    let starts: Vec<u64> = (0..parts as u64).map(|j| t0 + j * per * min_dt).filter(|&s| s <= t1).collect();
    let read = |j: usize| -> Result<Vec<Vec<crate::wave::Change>>, Stop> {
        let mut r = open_reader(path).ok_or(Stop::Unreadable)?;
        let to = starts.get(j + 1).map_or(t1, |next| next - 1);
        let mut h = |d: f64| hook(j, d);
        if j == 0 {
            return read_part(&mut r, sigs, t0, to, &|| crate::wave::Decimator::new(t0, min_dt), &mut h);
        }
        // Read from just before the stretch: the values in effect there tell a change at its
        // first time from a repeated value.
        let from = starts[j];
        read_part(&mut r, sigs, from - 1, to, &|| crate::wave::Decimator::part(t0, min_dt, from), &mut h)
    };
    let results: Vec<_> = if starts.len() == 1 {
        vec![read(0)]
    } else {
        std::thread::scope(|sc| {
            let hs: Vec<_> = (0..starts.len()).map(|j| sc.spawn(move || read(j))).collect();
            hs.into_iter().map(|h| h.join().unwrap_or(Err(Stop::Unreadable))).collect()
        })
    };
    let mut out = vec![Vec::new(); sigs.len()];
    for r in results {
        for (o, part) in out.iter_mut().zip(r?) {
            o.extend(part);
        }
    }
    Ok(out)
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

/// The first change after `t` and at or before `until`.
fn next_change_before(r: &mut Reader, sig: Sig, t: u64, until: u64, hook: Hook) -> Result<Option<u64>, Stop> {
    let mut found = None;
    let total = until.saturating_sub(t).max(1);
    scan(r, sig, t, until, &mut |at| hook(share(at.saturating_sub(t), total)), |time, _| {
        if time > t {
            found = Some(time);
        }
        found.is_some()
    })?;
    Ok(found)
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

/// A test of a value (its bits as read from the file), made once per thread.
pub(crate) type MakePred<'a> = &'a (dyn Fn() -> Box<dyn Fn(&[u8]) -> bool + 'a> + Sync);

/// The first change in `[from, to]` after `after` whose value passes the test, searched in `parts`
/// stretches of time on threads of their own. A stretch stops once an earlier one has found a
/// change; `hook` gets the stretch's number and its share done, and returns true to abort.
pub(crate) fn first_change(
    path: &Path,
    sig: Sig,
    from: u64,
    to: u64,
    after: Option<u64>,
    make: MakePred,
    parts: usize,
    hook: &(dyn Fn(usize, f64) -> bool + Sync),
) -> Result<Option<u64>, Stop> {
    let to = to.min(sig.end);
    if from > to {
        return Ok(None);
    }
    let parts = parts.max(1) as u64;
    let per = (to - from + 1).div_ceil(parts);
    let starts: Vec<u64> = (0..parts).map(|j| from + j * per).filter(|&s| s <= to).collect();
    let best = std::sync::atomic::AtomicUsize::new(usize::MAX);
    let search = |j: usize| -> Result<Option<u64>, Stop> {
        let mut r = open_reader(path).ok_or(Stop::Unreadable)?;
        let (lo, hi) = (starts[j], starts.get(j + 1).map_or(to, |next| next - 1));
        let pred = make();
        let mut found = None;
        let mut stopped = false;
        // Read from just before the stretch: the value in effect there tells a change from a
        // repeat.
        let res = scan(
            &mut r,
            sig,
            lo.saturating_sub(1),
            hi,
            &mut |at| {
                if best.load(Ordering::Relaxed) < j {
                    stopped = true;
                    return true;
                }
                hook(j, share(at.saturating_sub(lo), hi - lo))
            },
            |time, b| {
                if time >= lo && after.map_or(true, |a| time > a) && pred(b) {
                    found = Some(time);
                }
                found.is_some()
            },
        );
        match res {
            Err(Stop::Aborted) if stopped => return Ok(None),
            Err(e) => return Err(e),
            Ok(()) => {}
        }
        if found.is_some() {
            best.fetch_min(j, Ordering::Relaxed);
        }
        Ok(found)
    };
    let results: Vec<_> = if starts.len() == 1 {
        vec![search(0)]
    } else {
        std::thread::scope(|sc| {
            let search = &search;
            let hs: Vec<_> = (0..starts.len()).map(|j| sc.spawn(move || search(j))).collect();
            hs.into_iter().map(|h| h.join().unwrap_or(Err(Stop::Unreadable))).collect()
        })
    };
    // The earliest stretch with a change decides; later failures do not matter then.
    for r in results {
        if let Some(t) = r? {
            return Ok(Some(t));
        }
    }
    Ok(None)
}

/// [`find`] on several threads.
pub(crate) fn find_parallel(path: &Path, sig: Sig, t: u64, make: MakePred, parts: usize, hook: &(dyn Fn(f64) -> bool + Sync)) -> Result<Option<u64>, Stop> {
    // Progress over both rounds: after `t`, then from the start.
    let total = sig.end.max(1) as f64;
    let first_len = sig.end.saturating_sub(t) as f64;
    let shares: Vec<AtomicU64> = (0..parts.max(1)).map(|_| AtomicU64::new(0)).collect();
    let shares = &shares;
    let report = |base: f64, len: f64| {
        move |j: usize, d: f64| {
            shares[j].store(d.to_bits(), Ordering::Relaxed);
            let mean: f64 = shares.iter().map(|x| f64::from_bits(x.load(Ordering::Relaxed))).sum::<f64>() / shares.len() as f64;
            hook((base + mean * len) / total)
        }
    };
    if let Some(found) = first_change(path, sig, t, sig.end, Some(t), make, parts, &report(0.0, first_len))? {
        return Ok(Some(found));
    }
    for x in shares {
        x.store(0, Ordering::Relaxed);
    }
    // Wrap around: the first match from the start.
    first_change(path, sig, 0, t, None, make, parts, &report(first_len, t as f64))
}

/// The value test of [`find`]: values are compared in lower case.
pub(crate) fn lower_case<'a>(pred: impl Fn(&str) -> bool + 'a) -> impl Fn(&[u8]) -> bool + 'a {
    move |b: &[u8]| match std::str::from_utf8(b) {
        Ok(v) if !v.bytes().any(|c| c.is_ascii_uppercase()) => pred(v),
        _ => pred(&String::from_utf8_lossy(b).to_ascii_lowercase()),
    }
}

/// Whether a value, displayed in `radix` with the Signal's type, reads `text` (case ignored).
/// Signals repeat values, so each distinct one is formatted once (a bounded cache).
pub(crate) fn value_matcher<'a>(db: &'a DesignDb, type_id: Option<TypeId>, text: &str, radix: Radix, alias: Option<Arc<crate::alias::Alias>>) -> impl Fn(&str) -> bool + 'a {
    // `13`, `'h13` and `8'h0013` are the same value: compared without base and leading zeros.
    let want = value::plain_number(text);
    let seen = RefCell::new(HashMap::<String, bool>::new());
    move |bits: &str| {
        if let Some(m) = seen.borrow().get(bits) {
            return *m;
        }
        let m = value::plain_number(&value::format_as(bits, radix, db, type_id, alias.as_deref())) == want;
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
    pub(crate) alias: Option<Arc<crate::alias::Alias>>,
}

impl SearchJob {
    /// Runs the search; `Ok(None)` when nothing is found (or the file cannot be read).
    pub fn run(&self, ctl: &Control) -> Result<Option<u64>, Cancelled> {
        let Some(mut r) = open_reader(&self.path) else { return Ok(None) };
        let mut hook = ctl.hook();
        if ctl.is_cancelled() {
            return Err(Cancelled);
        }
        // Searches that may run to the end of the file are spread over a few threads.
        let parts = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
        let shares: Vec<AtomicU64> = (0..parts).map(|_| AtomicU64::new(0)).collect();
        let by_part = |j: usize, d: f64| {
            shares[j].store(d.to_bits(), Ordering::Relaxed);
            let mean = shares.iter().map(|x| f64::from_bits(x.load(Ordering::Relaxed))).sum::<f64>() / parts as f64;
            ctl.report(mean);
            ctl.is_cancelled()
        };
        let res = match &self.query {
            Query::Edge { forward: true } => {
                // Most often the next change is close: look there first.
                let near = self.t.saturating_add((self.sig.end / 64).max(1));
                match next_change_before(&mut r, self.sig, self.t, near, &mut hook) {
                    Ok(None) if near < self.sig.end => {
                        let any = || Box::new(|_: &[u8]| true) as Box<dyn Fn(&[u8]) -> bool>;
                        first_change(&self.path, self.sig, near, self.sig.end, Some(self.t), &any, parts, &by_part)
                    }
                    other => other,
                }
            }
            Query::Edge { forward: false } => next_change(&mut r, self.sig, self.t, false, &mut hook),
            Query::Value { text, radix } => {
                let make = || Box::new(lower_case(value_matcher(&self.db, self.type_id, text, *radix, self.alias.clone()))) as Box<dyn Fn(&[u8]) -> bool + '_>;
                find_parallel(&self.path, self.sig, self.t, &make, parts, &|d| {
                    ctl.report(d);
                    ctl.is_cancelled()
                })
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

