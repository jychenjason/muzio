//! Track windows read as background jobs: the same Tracks as the Session's own, and cancellable.
mod common;
use muzio_core::search::Control;
use muzio_core::session::{Fetch, View};
use muzio_core::value::Radix;
use muzio_core::Session;

fn session() -> Session {
    Session::open(common::golden_db("basic"), Some(&common::golden_wave("basic", "fst")), vec![]).unwrap()
}

#[test]
fn jobs_read_the_same_tracks_and_fields() {
    let mut s = session();
    let end = s.end_time();
    let ids: Vec<_> = ["tb_top.clk", "tb_top.u_dut.state", "tb_top.result", "tb_top.u_bus.pkt", "tb_top.u_dut.chain[1]"]
        .iter()
        .map(|p| s.db.signal_by_path(p).unwrap().id)
        .collect();
    for id in ids {
        for view in [View { t0: 0, t1: end, px: 1000 }, View { t0: 0, t1: end, px: 7 }, View { t0: 13, t1: 61, px: 40 }] {
            for radix in [Radix::Hex, Radix::Dec] {
                let Fetch::Job(job) = session().fetch_track(id, radix, view, true).unwrap() else { panic!("expected a job") };
                let got = job.run(&Control::default()).unwrap().pop().unwrap().1;
                let want_track = s.track(id, radix, view).unwrap();
                assert_eq!(serde_json::to_string(&got.track).unwrap(), serde_json::to_string(&want_track).unwrap());
                let is_struct = s.db.signal(id).unwrap().type_id.is_some();
                if is_struct {
                    let want = s.struct_tracks(id, radix, view).unwrap();
                    assert_eq!(serde_json::to_string(&got.fields).unwrap(), serde_json::to_string(&Some(want)).unwrap());
                } else {
                    assert!(got.fields.is_none());
                }
            }
        }
    }
}

#[test]
fn a_loaded_signal_is_answered_at_once() {
    let mut s = session();
    s.wave.as_mut().unwrap().load_many(&["tb_top.clk"]);
    let id = s.db.signal_by_path("tb_top.clk").unwrap().id;
    let view = View { t0: 0, t1: s.end_time(), px: 100 };
    assert!(matches!(s.fetch_track(id, Radix::Hex, view, false).unwrap(), Fetch::Done(_)));
}

#[test]
fn a_cancelled_job_stops() {
    let mut s = session();
    let id = s.db.signal_by_path("tb_top.clk").unwrap().id;
    let view = View { t0: 0, t1: s.end_time(), px: 100 };
    let Fetch::Job(job) = s.fetch_track(id, Radix::Hex, view, false).unwrap() else { panic!() };
    let ctl = Control::default();
    ctl.cancel();
    assert!(job.run(&ctl).is_err());
}

/// Many rows in one request: rows in memory are answered at once, the others come from one job
/// (one pass over the file), each in its place, the same as fetched one by one. A signal shown
/// in two rows is read once and given to both.
#[test]
fn a_batch_reads_every_row_like_single_fetches() {
    let mut s = session();
    let end = s.end_time();
    let paths = ["tb_top.clk", "tb_top.u_dut.state", "tb_top.result", "tb_top.u_bus.pkt", "tb_top.clk", "tb_top.u_dut.chain[1]", "tb_top.u_bus.valid"];
    s.wave.as_mut().unwrap().load_many(&["tb_top.result"]);
    let rows: Vec<_> = paths.iter().enumerate().map(|(i, p)| (s.db.signal_by_path(p).unwrap().id, i % 2 == 1)).collect();
    for view in [View { t0: 0, t1: end, px: 1000 }, View { t0: 0, t1: end, px: 7 }, View { t0: 13, t1: 61, px: 40 }] {
        let (mut done, job) = s.fetch_tracks(&rows, Radix::Hex, view).unwrap();
        let job = job.expect("rows not in memory need a job");
        assert!(done[2].is_some(), "a loaded signal is answered at once");
        assert_eq!(job.slots().collect::<Vec<_>>(), vec![0, 1, 3, 4, 5, 6]);
        let ctl = Control::default();
        for (slot, d) in job.run(&ctl).unwrap() {
            assert!(done[slot].replace(d).is_none(), "slot {slot} answered twice");
        }
        assert_eq!(ctl.progress(), 1.0);
        for (slot, &(id, fields)) in rows.iter().enumerate() {
            let got = done[slot].as_ref().expect("every row answered");
            let mut fresh = session();
            let Fetch::Job(one) = fresh.fetch_track(id, Radix::Hex, view, fields).unwrap() else { panic!() };
            let want = one.run(&Control::default()).unwrap().pop().unwrap().1;
            assert_eq!(serde_json::to_string(got).unwrap(), serde_json::to_string(&want).unwrap(), "{} {view:?}", paths[slot]);
        }
    }
}
