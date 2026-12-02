//! Tests name candidates against the ETPF name-hash table.
//! usage: namecrack <targets.bin (u64 LE)> <separator or ""> <list1> [list2] [list3]
//! Every combination word1 SEP word2 SEP word3 is hashed with
//! MurmurHash3_x64_128 (seed 0, first 64 bits); hits are printed.
use std::collections::HashSet;
use std::io::Write;

#[inline]
fn fmix(mut k: u64) -> u64 {
    k ^= k >> 33;
    k = k.wrapping_mul(0xff51afd7ed558ccd);
    k ^= k >> 33;
    k = k.wrapping_mul(0xc4ceb9fe1a85ec53);
    k ^ (k >> 33)
}

fn name_hash(b: &[u8]) -> u64 {
    const C1: u64 = 0x87c37b91114253d5;
    const C2: u64 = 0x4cf5ad432745937f;
    let (mut h1, mut h2) = (0u64, 0u64);
    let n = b.len();
    let mut chunks = b.chunks_exact(16);
    for c in &mut chunks {
        let k1 = u64::from_le_bytes(c[..8].try_into().unwrap());
        let k2 = u64::from_le_bytes(c[8..].try_into().unwrap());
        h1 ^= k1.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
        h1 = h1.rotate_left(27).wrapping_add(h2).wrapping_mul(5).wrapping_add(0x52dce729);
        h2 ^= k2.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
        h2 = h2.rotate_left(31).wrapping_add(h1).wrapping_mul(5).wrapping_add(0x38495ab5);
    }
    let t = chunks.remainder();
    let mut buf = [0u8; 16];
    buf[..t.len()].copy_from_slice(t);
    let k1 = u64::from_le_bytes(buf[..8].try_into().unwrap());
    let k2 = u64::from_le_bytes(buf[8..].try_into().unwrap());
    if t.len() > 8 {
        h2 ^= k2.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
    }
    if !t.is_empty() {
        h1 ^= k1.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
    }
    h1 ^= n as u64;
    h2 ^= n as u64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    fmix(h1).wrapping_add(fmix(h2))
}

fn load(path: &str) -> Vec<Vec<u8>> {
    if path == "-" {
        return vec![Vec::new()];
    }
    let text = std::fs::read(path).expect("word list");
    let mut out: Vec<Vec<u8>> = text
        .split(|&c| c == b'\n' || c == b'\r')
        .map(|l| l.trim_ascii().to_ascii_lowercase())
        .filter(|l| !l.is_empty() || false)
        .collect();
    out.sort();
    out.dedup();
    out
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    assert_eq!(name_hash(b"overpassmedium"), 0xC78E6FB422B99E99);
    let raw = std::fs::read(&a[1]).expect("targets");
    let targets: HashSet<u64> = raw.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect();
    // 2^27-bit prefilter keeps the hot loop out of the hash set.
    let mut filter = vec![0u64; 1 << 21];
    for &t in &targets {
        filter[((t >> 6) & 0x1f_ffff) as usize] |= 1 << (t & 63);
    }
    let sep = a[2].as_bytes().to_vec();
    let l1 = load(&a[3]);
    let l2 = if a.len() > 4 { load(&a[4]) } else { vec![Vec::new()] };
    let l3 = if a.len() > 5 { load(&a[5]) } else { vec![Vec::new()] };
    let has2 = a.len() > 4 && a[4] != "-";
    let has3 = a.len() > 5 && a[5] != "-";
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    let (targets, filter, sep, l1, l2, l3) = (&targets, &filter, &sep, &l1, &l2, &l3);
    std::thread::scope(|s| {
        for t in 0..threads {
            s.spawn(move || {
                let mut buf: Vec<u8> = Vec::with_capacity(128);
                let mut hits = Vec::new();
                for w1 in l1.iter().skip(t).step_by(threads) {
                    for w2 in l2.iter() {
                        buf.clear();
                        buf.extend_from_slice(w1);
                        if has2 {
                            buf.extend_from_slice(sep);
                            buf.extend_from_slice(w2);
                        }
                        let base = buf.len();
                        for w3 in l3.iter() {
                            buf.truncate(base);
                            if has3 {
                                buf.extend_from_slice(sep);
                                buf.extend_from_slice(w3);
                            }
                            let h = name_hash(&buf);
                            if filter[((h >> 6) & 0x1f_ffff) as usize] >> (h & 63) & 1 == 1 && targets.contains(&h) {
                                hits.push(buf.clone());
                            }
                        }
                    }
                }
                let out = std::io::stdout();
                let mut out = out.lock();
                for h in hits {
                    out.write_all(&h).unwrap();
                    out.write_all(b"\n").unwrap();
                }
            });
        }
    });
}
