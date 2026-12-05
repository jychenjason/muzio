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
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Change {
    pub time: u64,
    pub bits: String,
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
        self.inner.load_signals(&[sr]);
        Some(sr)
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
            let c = Change { time: time.max(t0), bits: bits(val) };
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
