//! Searches as background jobs: same answers as the Session's own searches, and cancellable.
mod common;
use muzio_core::search::{Control, Query, Search};
use muzio_core::value::Radix;
use muzio_core::Session;

fn session() -> Session {
    Session::open(common::golden_db("basic"), Some(&common::golden_wave("basic", "fst")), vec![]).unwrap()
}

fn queries(values: &[&str]) -> Vec<Query> {
    let mut q = vec![Query::Edge { forward: true }, Query::Edge { forward: false }];
    for v in values {
        q.push(Query::Value { text: v.to_string(), radix: Radix::Hex });
    }
    q
}

#[test]
fn jobs_answer_like_the_session() {
    let mut s = session();
    let end = s.end_time();
    for (path, values) in [("tb_top.clk", &["0", "1"][..]), ("tb_top.u_dut.state", &["load", "done", "idle"]), ("tb_top.result", &["23", "ff"])] {
        let id = s.db.signal_by_path(path).unwrap().id;
        for t in 0..=end + 1 {
            for q in queries(values) {
                // A fresh Session each time: nothing loaded, so the search becomes a job.
                let mut fresh = session();
                let Search::Job(job) = fresh.search(id, t, q.clone()) else { panic!("{path}: expected a job") };
                let got = job.run(&Control::default()).unwrap();
                let want = match &q {
                    Query::Edge { forward } => s.next_change(id, t, *forward),
                    Query::Value { text, radix } => s.find_value(id, t, text, *radix),
                };
                assert_eq!(got, want, "{path} {q:?} from {t}");
            }
        }
    }
}

#[test]
fn a_loaded_signal_is_answered_at_once() {
    let mut s = session();
    let id = s.db.signal_by_path("tb_top.clk").unwrap().id;
    s.wave.as_mut().unwrap().load_many(&["tb_top.clk"]);
    let want = s.next_change(id, 3, true);
    assert!(matches!(s.search(id, 3, Query::Edge { forward: true }), Search::Done(t) if t == want));
}

#[test]
fn a_cancelled_job_stops_and_says_so() {
    let mut s = session();
    let id = s.db.signal_by_path("tb_top.clk").unwrap().id;
    let Search::Job(job) = s.search(id, 0, Query::Value { text: "z".into(), radix: Radix::Bin }) else { panic!() };
    let ctl = Control::default();
    ctl.cancel();
    assert!(job.run(&ctl).is_err());
}

#[test]
fn a_finished_job_reports_full_progress() {
    let mut s = session();
    let id = s.db.signal_by_path("tb_top.clk").unwrap().id;
    let Search::Job(job) = s.search(id, 0, Query::Value { text: "z".into(), radix: Radix::Bin }) else { panic!() };
    let ctl = Control::default();
    assert_eq!(job.run(&ctl), Ok(None));
    assert_eq!(ctl.progress(), 1.0);
}
