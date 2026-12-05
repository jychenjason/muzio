//! Times the waveform operations the UI depends on: `bench <db> <wave> [signal paths...]`.
use std::time::Instant;
use muzio_core::session::View;
use muzio_core::value::Radix;
use muzio_core::Session;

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
    if let Some(w) = s.wave.as_mut() {
        let end = w.end_time();
        for p in &a[3..] {
            let mut fresh = muzio_core::Waveform::open(&a[2]).unwrap();
            for (what, fwd) in [("next edge", true), ("prev edge", false)] {
                let t = Instant::now();
                let r = fresh.next_change(p, end / 2 + 3, fwd);
                println!("{what} {p:<52} {:>9.1?}  {r:?}", t.elapsed());
            }
            let target = fresh.values_at(&[p.as_str()], end / 2 + 5000).pop().flatten();
            let t = Instant::now();
            let r = fresh.find(p, end / 2, |b| Some(b) == target.as_deref());
            println!("find value {p:<51} {:>9.1?}  {r:?}", t.elapsed());
        }
    }
    for p in &a[3..] {
        let id = s.db.signal_by_path(p).unwrap().id;
        let view = View { t0: 0, t1: s.end_time(), px: 1600 };
        let t = Instant::now();
        let fetch = s.fetch_track(id, Radix::Hex, view, false).unwrap();
        let setup = t.elapsed();
        if let muzio_core::session::Fetch::Job(job) = fetch {
            let t = Instant::now();
            let d = job.run(&muzio_core::search::Control::default()).unwrap().pop().unwrap().1;
            println!("track job {p:<52} setup {setup:>7.1?} (Session held), run {:>7.1?} (free)  {} entries", t.elapsed(), d.track.changes.len());
        }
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
