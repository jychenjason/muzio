//! VCD support: the same simulation dumped as VCD and as FST must look the same through the
//! Session (binding, values, annotations, tracks, searches). The FST paths are tested in depth
//! elsewhere; here the VCD ones are held to them.
mod common;
use muzio_core::search::{Control, Query, Search};
use muzio_core::session::{Fetch, View};
use muzio_core::value::Radix;
use muzio_core::Session;

fn open(ext: &str) -> Session {
    Session::open(common::golden_db("basic"), Some(&common::golden_wave("basic", ext)), vec![]).unwrap()
}

fn json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap()
}

#[test]
fn vcd_binds_the_same_signals() {
    let (vcd, fst) = (open("vcd"), open("fst"));
    assert_eq!(vcd.end_time(), fst.end_time());
    assert_eq!(vcd.timescale_fs(), fst.timescale_fs());
    let mut both = 0;
    for g in fst.db.signals() {
        assert_eq!(vcd.binding.wave_path(g.id).is_some(), fst.binding.wave_path(g.id).is_some(), "{}", g.path);
        both += fst.binding.wave_path(g.id).is_some() as usize;
    }
    assert!(both > 20, "only {both} bound");
}

#[test]
fn vcd_values_and_annotations_match_fst() {
    let (mut vcd, mut fst) = (open("vcd"), open("fst"));
    let ids: Vec<_> = fst.db.signals().map(|g| g.id).collect();
    let scopes: Vec<_> = ["tb_top", "tb_top.u_dut", "tb_top.u_dut.g_stage[1].u_stage"].iter().map(|p| fst.db.scope_by_path(p).unwrap().id).collect();
    for t in 0..=fst.end_time() + 1 {
        for radix in [Radix::Hex, Radix::Dec] {
            assert_eq!(vcd.values_at(&ids, t, radix), fst.values_at(&ids, t, radix), "values at {t}");
        }
        for s in &scopes {
            assert_eq!(json(&vcd.annotations(*s, t, Radix::Hex)), json(&fst.annotations(*s, t, Radix::Hex)), "annotations at {t}");
        }
    }
}

#[test]
fn vcd_tracks_and_fields_match_fst() {
    let (mut vcd, mut fst) = (open("vcd"), open("fst"));
    let end = fst.end_time();
    let ids: Vec<_> = fst.db.signals().filter(|g| fst.binding.wave_path(g.id).is_some()).map(|g| g.id).collect();
    for view in [View { t0: 0, t1: end, px: 1000 }, View { t0: 0, t1: end, px: 9 }, View { t0: 17, t1: 77, px: 30 }] {
        for id in &ids {
            let mut a = vcd.track(*id, Radix::Hex, view).unwrap();
            let b = fst.track(*id, Radix::Hex, view).unwrap();
            a.wave_path = b.wave_path.clone(); // names may differ in form between the formats
            assert_eq!(json(&a.changes), json(&b.changes), "{} {view:?}", b.path);
            assert_eq!(json(&vcd.struct_tracks(*id, Radix::Dec, view).unwrap()), json(&fst.struct_tracks(*id, Radix::Dec, view).unwrap()));
            // A VCD is not read in the background: fetching answers at once, like the FST job.
            let Fetch::Done(d) = vcd.fetch_track(*id, Radix::Hex, view, true).unwrap() else { panic!("VCD fetch should be immediate") };
            assert_eq!(json(&d.track.changes), json(&b.changes));
        }
    }
}

#[test]
fn vcd_searches_match_fst() {
    let (mut vcd, mut fst) = (open("vcd"), open("fst"));
    let end = fst.end_time();
    for (path, values) in [("tb_top.clk", &["0", "1"][..]), ("tb_top.u_dut.state", &["load", "run", "idle"]), ("tb_top.result", &["23", "ff"])] {
        let id = fst.db.signal_by_path(path).unwrap().id;
        for t in 0..=end + 1 {
            let mut queries = vec![Query::Edge { forward: true }, Query::Edge { forward: false }];
            queries.extend(values.iter().map(|v| Query::Value { text: v.to_string(), radix: Radix::Hex }));
            for q in queries {
                let Search::Done(got) = vcd.search(id, t, q.clone()) else { panic!("VCD search should be immediate") };
                let want = match open("fst").search(id, t, q.clone()) {
                    Search::Done(w) => w,
                    Search::Job(j) => j.run(&Control::default()).unwrap(),
                };
                assert_eq!(got, want, "{path} {q:?} from {t}");
            }
        }
        let _ = &mut fst;
    }
}

fn arrays(ext: &str) -> Session {
    Session::open(common::golden_db("arrays"), Some(&common::golden_wave("arrays", ext)), vec![]).unwrap()
}

/// Verilator writes 1-bit unpacked array elements to a VCD as `flag[0]` (like a bit index) and
/// a 1-bit vector as `one [0:0]`: both must bind as they do from the FST.
#[test]
fn vcd_array_elements_and_one_bit_vectors_bind_like_fst() {
    let (mut vcd, mut fst) = (arrays("vcd"), arrays("fst"));
    let ids: Vec<_> = fst.db.signals().map(|g| (g.id, g.path.clone())).collect();
    for (id, path) in &ids {
        assert_eq!(vcd.binding.wave_path(*id).is_some(), fst.binding.wave_path(*id).is_some(), "{path}");
    }
    for p in ["tb_top.flag[0]", "tb_top.flag[1]", "tb_top.flag[2]", "tb_top.one", "tb_top.nib[1]"] {
        let id = fst.db.signal_by_path(p).unwrap().id;
        assert!(vcd.binding.wave_path(id).is_some(), "{p} unbound in the VCD");
    }
    // The array itself holds no single value.
    let flag = fst.db.signal_by_path("tb_top.flag").unwrap().id;
    assert_eq!(vcd.binding.wave_path(flag), fst.binding.wave_path(flag));
    let all: Vec<_> = ids.iter().map(|(id, _)| *id).collect();
    for t in 0..=fst.end_time() {
        assert_eq!(vcd.values_at(&all, t, Radix::Hex), fst.values_at(&all, t, Radix::Hex), "at {t}");
    }
}

/// An array too large to list its elements in the Design Database: an element is a Signal when
/// asked for by path, and binds to its waveform variable.
#[test]
fn elements_of_a_large_array_are_made_when_asked_for() {
    for ext in ["fst", "vcd"] {
        let mut s = arrays(ext);
        let big = s.db.signal_by_path("tb_top.big").unwrap();
        assert_eq!(big.lazy_range, Some((0, 4999)));
        assert!(big.elements.is_empty());
        let big_id = big.id;
        assert!(s.db.signal_by_path("tb_top.big[5000]").is_none());
        let el = s.db.signal_by_path("tb_top.big[4321]").unwrap();
        let (id, width, parent) = (el.id, el.width, el.parent);
        assert_eq!((width, parent), (8, Some(big_id)));
        // The same element each time, by path or by id.
        assert_eq!(s.db.signal_by_path("tb_top.big[4321]").unwrap().id, id);
        assert_eq!(s.db.signal(id).unwrap().path, "tb_top.big[4321]");
        assert!(s.binding.wave_path(id).is_some(), "{ext}: big[4321] unbound");
        assert_eq!(s.values_at(&[id], 5, Radix::Hex), vec![Some("'he1".into())], "{ext}");
        assert_eq!(s.values_at(&[id], 25, Radix::Hex), vec![Some("'h7e".into())], "{ext}");
        // Tracing an element finds the array's drivers.
        assert!(!muzio_core::trace::trace(&s.db, id, muzio_core::trace::Role::Driver).is_empty());
    }
}
