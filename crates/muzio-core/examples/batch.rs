//! Full-view Tracks of many signals: one batch job against one job per signal, all running at
//! once (as the app did): `batch <db> <wave> <scope> [n]`.
use std::time::Instant;
use muzio_core::search::Control;
use muzio_core::session::{Fetch, View};
use muzio_core::value::Radix;
use muzio_core::Session;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n: usize = a.get(4).map_or(50, |s| s.parse().unwrap());
    let mut s = Session::open(&a[1], Some(std::path::Path::new(&a[2])), vec![]).unwrap();
    let ids: Vec<_> = s
        .db
        .signals()
        .filter(|g| g.path.starts_with(&a[3]) && s.binding.wave_path(g.id).is_some())
        .map(|g| g.id)
        .take(n)
        .collect();
    // VIEW=t0,t1 for a part of the file.
    let view = match std::env::var("VIEW") {
        Ok(v) => {
            let (a, b) = v.split_once(',').unwrap();
            View { t0: a.parse().unwrap(), t1: b.parse().unwrap(), px: 1000 }
        }
        Err(_) => View { t0: 0, t1: s.end_time(), px: 1600 },
    };
    let rows: Vec<_> = ids.iter().map(|id| (*id, false)).collect();

    let t = Instant::now();
    let (_, job) = s.fetch_tracks(&rows, Radix::Hex, view).unwrap();
    let got = job.unwrap().run(&Control::default()).unwrap();
    println!("{} signals, one batch job:      {:>7.2?}", got.len(), t.elapsed());

    // EACH=1: also one job per signal, all at once (as the app once did).
    if std::env::var("EACH").is_err() {
        return;
    }
    let t = Instant::now();
    let jobs: Vec<_> = ids
        .iter()
        .map(|id| match s.fetch_track(*id, Radix::Hex, view, false).unwrap() {
            Fetch::Job(j) => j,
            Fetch::Done(_) => panic!("loaded"),
        })
        .collect();
    std::thread::scope(|sc| {
        for j in &jobs {
            sc.spawn(|| j.run(&Control::default()).unwrap());
        }
    });
    println!("{} signals, a job each at once: {:>7.2?}", jobs.len(), t.elapsed());
}
