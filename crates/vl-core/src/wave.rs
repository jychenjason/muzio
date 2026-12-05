//! Waveform File access (VCD / FST) through `wellen`.
use crate::Result;
use std::collections::HashMap;
use std::path::Path;
use wellen::{simple, SignalValueRef, TimeTableIdx, VarRef};

pub struct Waveform {
    inner: simple::Waveform,
    vars: HashMap<String, VarRef>,
    /// Variable paths in file order.
    order: Vec<String>,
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
        let inner = simple::read(path)?;
        let h = inner.hierarchy();
        let mut vars = HashMap::new();
        let mut order = Vec::new();
        for v in h.all_vars() {
            let name = h[v].full_name(h);
            if vars.insert(name.clone(), v).is_none() {
                order.push(name);
            }
        }
        Ok(Self { inner, vars, order })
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

    /// Values of many variables at `time`.
    pub fn values_at(&mut self, paths: &[&str], time: u64) -> Vec<Option<String>> {
        self.load_many(paths);
        paths.iter().map(|p| self.value_at(p, time)).collect()
    }

    /// Changes in `[t0, t1]` for drawing, starting with the value in effect at `t0`. Changes less
    /// than `min_dt` apart are collapsed into one `dense` entry followed by the value the run settles
    /// to, so a window holds at most about `2 * (t1 - t0) / min_dt` entries whatever the activity.
    pub fn window(&mut self, path: &str, t0: u64, t1: u64, min_dt: u64) -> Option<Vec<Change>> {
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
            let dense_end = after(t + min_dt.max(1) - 1);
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
        Some(bits(sig.get_value_at(&off, 0)))
    }

    /// Time of the nearest change strictly after (or before) `t`.
    pub fn next_change(&mut self, path: &str, t: u64, forward: bool) -> Option<u64> {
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
