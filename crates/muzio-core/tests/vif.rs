//! Virtual Interface accesses (golden/vif): class code drives and reads interface signals through
//! `virtual` handles. Which Instance a handle points to is only known at run time, so each access is
//! listed, marked `vif`, for every Instance of the interface.
mod common;
use muzio_core::trace::{trace, Role};
use muzio_core::DesignDb;

fn db() -> DesignDb {
    DesignDb::open(common::golden_db_top("vif", "tb_top")).unwrap()
}

/// `(line, kind)` of each hit.
fn hits(db: &DesignDb, path: &str, role: Role) -> Vec<(u32, String)> {
    let mut v: Vec<_> = trace(db, db.signal_by_path(path).unwrap().id, role)
        .into_iter()
        .map(|h| (h.loc.line, h.kind))
        .collect();
    v.sort();
    v.dedup();
    v
}

fn vif(lines: &[u32]) -> Vec<(u32, String)> {
    lines.iter().map(|l| (*l, "vif".to_string())).collect()
}

#[test]
fn class_drives_through_a_virtual_interface_are_marked() {
    let db = db();
    // Both Instances: the handle could point to either.
    for bus in ["tb_top.u_bus0", "tb_top.u_bus1"] {
        assert_eq!(hits(&db, &format!("{bus}.valid"), Role::Driver), vif(&[24, 27]), "{bus}");
    }
}

#[test]
fn clocking_block_drives_reach_the_signal() {
    let db = db();
    assert_eq!(hits(&db, "tb_top.u_bus0.data", Role::Driver), vif(&[25]));
}

#[test]
fn reads_through_a_virtual_interface_are_marked_loads() {
    let db = db();
    // In a specialization of a parameterized class too.
    assert_eq!(hits(&db, "tb_top.u_bus1.data", Role::Load), vif(&[35]));
    let ready = hits(&db, "tb_top.u_bus0.ready", Role::Load);
    assert!(ready.contains(&(27, "vif".to_string())), "{ready:?}");
}

#[test]
fn structural_drivers_are_kept_beside_virtual_interface_ones() {
    let db = db();
    // ready is assigned in dut through the interface port, and nowhere through a handle.
    assert_eq!(hits(&db, "tb_top.u_bus0.ready", Role::Driver), [(14, "assign".to_string())]);
}

#[test]
fn accesses_through_an_array_of_handles_reach_every_instance_of_an_instance_array() {
    let db = db();
    for lane in ["tb_top.u_lanes.u_lane[0]", "tb_top.u_lanes.u_lane[1]"] {
        assert_eq!(hits(&db, &format!("{lane}.req"), Role::Driver), vif(&[73, 75]), "{lane}");
    }
}

#[test]
fn clocking_variables_bound_to_another_signal_reach_that_signal() {
    let db = db();
    // `output tag = tag_q`: a write of cb.tag drives tag_q.
    assert_eq!(hits(&db, "tb_top.u_lanes.u_lane[0].tag_q", Role::Driver), vif(&[74]));
    // `input gnt = gnt_q`: reading cb.gnt reads gnt_q; the clocking block samples it.
    assert_eq!(
        hits(&db, "tb_top.u_lanes.u_lane[1].gnt_q", Role::Load),
        [(65, "clocking".to_string()), (75, "vif".to_string())]
    );
}
