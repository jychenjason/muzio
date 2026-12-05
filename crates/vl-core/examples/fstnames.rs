//! Raw FST hierarchy entries whose names contain a text: `fstnames <fst> <text>`.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let f = std::io::BufReader::new(std::fs::File::open(&a[1]).unwrap());
    let mut r = fst_reader::FstReader::open(f).unwrap();
    let mut depth = 0;
    r.read_hierarchy(|e| match e {
        fst_reader::FstHierarchyEntry::Scope { name, .. } => { depth += 1; if name.contains(&a[2]) { println!("{depth} scope {name:?}"); } }
        fst_reader::FstHierarchyEntry::UpScope => depth -= 1,
        fst_reader::FstHierarchyEntry::Var { name, length, .. } => { if name.contains(&a[2]) { println!("{depth} var {name:?} len {length}"); } }
        _ => {}
    }).unwrap();
}
