use anathema_xlat::decode::{decode, Insn};
use std::collections::BTreeMap;

fn main() {
    let mut tot: BTreeMap<String, (usize, u32, String)> = BTreeMap::new();
    for p in std::env::args().skip(1) {
        let b = std::fs::read(&p).unwrap();
        for (i, c) in b.chunks_exact(4).enumerate() {
            let w = u32::from_le_bytes(c.try_into().unwrap());
            if let Insn::Unsup(t) = decode(w) {
                let key = format!("{} {:08x}", t, w & 0xffe0fc00);
                let e = tot.entry(key).or_insert((0, w, format!("{}+{:#x}", p.rsplit("/").next().unwrap(), i * 4)));
                e.0 += 1;
            }
        }
    }
    let mut v: Vec<_> = tot.into_iter().collect();
    v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    for (k, (n, w, at)) in v {
        println!("{:6} {} eg {:08x} {}", n, k, w, at);
    }
}
