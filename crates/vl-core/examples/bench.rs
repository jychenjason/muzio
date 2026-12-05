//! Times the waveform operations the UI depends on: `bench <db> <wave> [signal paths...]`.
use std::time::Instant;
use vl_core::session::View;
use vl_core::value::Radix;
use vl_core::Session;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = Instant::now();
    let mut s = Session::open(&a[1], Some(std::path::Path::new(&a[2])), vec![]).unwrap();
    println!("open + bind        {:>9.1?}  (end time {})", t.elapsed(), s.end_time());
    for p in &a[3..] {
        let id = s.db.signal_by_path(p).unwrap().id;
        let t = Instant::now();
        let view = View { t0: 0, t1: s.end_time(), px: 1600 };
        let tr = s.track(id, Radix::Hex, view).unwrap();
        println!("track {p:<60} {:>9.1?}  {} entries (full view, 1600px)", t.elapsed(), tr.changes.len());
        let e = s.end_time();
        let t = Instant::now();
        let view = View { t0: e / 2, t1: e / 2 + e / 1000, px: 1600 };
        let tr = s.track(id, Radix::Hex, view).unwrap();
        println!("      zoomed 1/1000 {:>9.1?}  {} entries", t.elapsed(), tr.changes.len());
    }
    let core = s.db.scope_by_path("tb_ibex.u_sys.u_top.u_ibex_top.u_ibex_core").unwrap().id;
    let end = s.end_time();
    let t = Instant::now();
    let n = s.annotations(core, end / 2, Radix::Hex).len();
    println!("annotations core   {:>9.1?}  {n} values (first)", t.elapsed());
    let t = Instant::now();
    let n = s.annotations(core, end / 3, Radix::Hex).len();
    println!("annotations core   {:>9.1?}  {n} values (again, loaded)", t.elapsed());
    let mut worst = std::time::Duration::ZERO;
    let mut total = std::time::Duration::ZERO;
    for k in 1..=20u64 {
        let t = Instant::now();
        s.annotations(core, end / 21 * k + k * 7919, Radix::Hex);
        let d = t.elapsed();
        worst = worst.max(d);
        total += d;
    }
    println!("annotations x20    mean {:>7.1?}  worst {:>7.1?}", total / 20, worst);
}
