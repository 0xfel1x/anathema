use anathema_xlat::decode::{decode, Insn};
use std::collections::BTreeMap;
fn main() {
    let b = std::fs::read("/tmp/fw.bin").unwrap();
    let names = std::fs::read_to_string("/tmp/fw.fn").unwrap();
    let names: Vec<&str> = names.lines().collect();
    let mut m: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for (i, c) in b.chunks_exact(4).enumerate() {
        let w = u32::from_le_bytes(c.try_into().unwrap());
        if let Insn::Unsup(t) = decode(w) {
            *m.entry(names[i].to_string()).or_default().entry(format!("{}:{:08x}", t, w)).or_default() += 1;
        }
    }
    for (f, v) in m {
        let s: Vec<String> = v.iter().take(6).map(|(k, n)| format!("{}x{}", k, n)).collect();
        println!("{} | {}", f, s.join(" "));
    }
}
