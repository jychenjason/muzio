//! Search jobs on a large file: `searchbench <db> <wave> <signal>...`.
use std::time::Instant;
use muzio_core::search::{Control, Query, Search};
use muzio_core::value::Radix;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut s = muzio_core::Session::open(&a[1], Some(std::path::Path::new(&a[2])), vec![]).unwrap();
    let end = s.end_time();
    for p in &a[3..] {
        let id = s.db.signal_by_path(p).unwrap().id;
        for (name, q) in [
            ("next edge", Query::Edge { forward: true }),
            ("prev edge", Query::Edge { forward: false }),
            ("no-match value", Query::Value { text: "never".into(), radix: Radix::Hex }),
        ] {
            let t = Instant::now();
            let r = match s.search(id, end / 2, q) {
                Search::Done(x) => x,
                Search::Job(j) => j.run(&Control::default()).unwrap(),
            };
            println!("{name:<15} {p:<48} {:>8.1?}  {r:?}", t.elapsed());
        }
    }
}
