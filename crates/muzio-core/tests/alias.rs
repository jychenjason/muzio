//! Aliases on golden/alias: an FSM kept in parameters shows its state names.
mod common;
use muzio_core::session::View;
use muzio_core::value::Radix;
use muzio_core::Session;

fn session() -> Session {
    Session::open(common::golden_db("alias"), Some(&common::golden_wave("alias", "fst")), vec![]).unwrap()
}

fn names(s: &mut Session, path: &str) -> Vec<(u64, String)> {
    let id = s.db.signal_by_path(path).unwrap().id;
    s.alias_list(id)
}

fn texts(s: &mut Session, path: &str) -> Vec<String> {
    let id = s.db.signal_by_path(path).unwrap().id;
    let t = s.track(id, Radix::Hex, View { t0: 0, t1: s.end_time(), px: 1000 }).unwrap();
    t.changes.into_iter().map(|c| c.text).collect()
}

fn pairs(v: &[(u64, &str)]) -> Vec<(u64, String)> {
    v.iter().map(|(a, b)| (*a, b.to_string())).collect()
}

#[test]
fn the_state_of_an_fsm_in_localparams_is_named() {
    let mut s = session();
    let states = pairs(&[(0, "S_IDLE"), (1, "S_WAIT"), (2, "S_SEND"), (3, "S_DONE")]);
    assert_eq!(names(&mut s, "tb_top.u_ctrl.st"), states, "case labels and assignments");
    assert_eq!(names(&mut s, "tb_top.u_ctrl.st_next"), pairs(&[(0, "S_IDLE"), (1, "S_WAIT"), (2, "S_SEND"), (3, "S_DONE")]), "assigned only");
    assert_eq!(names(&mut s, "tb_top.state"), states, "through the output port and `assign st_o = st`");
    let t = texts(&mut s, "tb_top.u_ctrl.st");
    assert_eq!(&t[..5], ["S_IDLE", "S_WAIT", "S_SEND", "S_DONE", "S_IDLE"], "{t:?}");
}

#[test]
fn package_parameters_name_values_and_one_parameter_is_no_fsm() {
    let mut s = session();
    // `mode = (mode == M_LOW) ? ctrl_pkg::M_HIGH : M_LOW` is no plain name; `mode = M_OFF` is.
    // One name is not enough: no alias.
    assert_eq!(names(&mut s, "tb_top.mode"), vec![]);
    assert_eq!(names(&mut s, "tb_top.u_ctrl.cnt"), vec![], "only compared with LIMIT");
    assert_eq!(names(&mut s, "tb_top.code"), vec![]);
    assert_eq!(names(&mut s, "tb_top.busy"), vec![]);
}

#[test]
fn an_alias_set_by_hand_is_used_and_can_be_removed() {
    let mut s = session();
    let code = s.db.signal_by_path("tb_top.code").unwrap().id;
    let a = muzio_core::alias::parse("3 THREE\n6 SIX\n").unwrap();
    s.set_alias(code, a);
    let t = texts(&mut s, "tb_top.code");
    assert_eq!(t, ["'h0", "THREE", "SIX"], "a value without a name keeps its number");
    assert_eq!(s.values_at(&[code], s.end_time(), Radix::Hex), vec![Some("SIX".to_string())]);
    assert_eq!(s.find_value(code, 0, "six", Radix::Hex).is_some(), true, "a value is found by its name");
    let st = s.db.signal_by_path("tb_top.u_ctrl.st").unwrap().id;
    s.set_alias(st, vec![]);
    assert_eq!(texts(&mut s, "tb_top.u_ctrl.st")[..2], ["'h0", "'h1"], "removed: numbers, not looked for again");
    assert_eq!(s.alias_from_source(st).len(), 4, "the source still offers them");
}
