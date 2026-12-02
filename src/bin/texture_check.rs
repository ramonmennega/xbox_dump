//! Checks the Rust texture path (gfx10_tile.rs + texture.rs) against the Python previews.
//!
//!   texture_check <spans_dir> <previews_dir> [first_record] [count]
//!
//! For every record in `<spans_dir>/span_index.csv` it plans mip 0 from the descriptor
//! and the span size (texture::plan_layout), decodes it from the exported span file,
//! and compares the pixels with the PNG that tools/preview_spans.py wrote. Read only.
#![allow(dead_code)]

#[path = "../bcpack.rs"]
mod bcpack;
#[path = "../etpf.rs"]
mod etpf;
#[path = "../gfx10_tile.rs"]
mod gfx10_tile;
#[path = "../rds5.rs"]
mod rds5;
#[path = "../texture.rs"]
mod texture;

mod scanner {
    pub struct LoadedImage {
        pub name: String,
        pub width: u32,
        pub height: u32,
        pub rgba: Vec<u8>,
    }
}

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: texture_check <spans_dir> <previews_dir> [first_record] [count]");
        std::process::exit(2);
    }
    let (spans, previews) = (Path::new(&args[0]), Path::new(&args[1]));
    let first: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(0);
    let count: usize = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);

    let index = read_csv(&spans.join("span_index.csv"));
    let python_status: HashMap<String, (String, String)> = read_csv(&previews.join("preview_index.csv"))
        .into_iter()
        .map(|r| (r["record"].clone(), (r["status"].clone(), r["png"].clone())))
        .collect();

    let started = Instant::now();
    let mut tally: BTreeMap<String, usize> = BTreeMap::new();
    let mut problems = Vec::new();
    for row in index.iter().filter(|r| r["record"].parse::<usize>().map(|n| n >= first).unwrap_or(false)).take(count) {
        let rec = &row["record"];
        let hex = |k: &str| u32::from_str_radix(&row[k], 16).unwrap();
        let desc = etpf::EtpfTextureDescriptor::from_raw(
            rec.parse().unwrap(),
            [hex("descriptor_a"), hex("descriptor_b"), hex("id"), hex("tail")],
            u64::from_str_radix(&row["name_hash"], 16).unwrap_or(0),
        );
        let (py_status, png) = python_status.get(rec).cloned().unwrap_or_default();
        let span_bytes: u64 = row["span_bytes"].parse().unwrap();
        let fmt = &row["format"];
        let plan = if row["complete"] == "yes" {
            texture::plan_layout(&desc, span_bytes)
        } else {
            Err("undecoded_bcpack".to_owned())
        };
        let python_drew = !png.is_empty();
        let key = match (&plan, python_drew) {
            (Err(reason), false) => format!("both skip      {fmt:<10} {reason}"),
            (Err(reason), true) => {
                problems.push(format!("record {rec}: Rust skips ({reason}), Python drew it ({py_status})"));
                format!("RUST SKIPS     {fmt:<10} {reason}")
            }
            (Ok(_), false) => format!("only Rust      {fmt:<10} python: {py_status}"),
            (Ok(layout), true) => {
                let data = std::fs::read(spans.join(&row["file"])).expect("span file");
                match layout.decode(&desc, &data) {
                    Err(e) => {
                        problems.push(format!("record {rec}: decode failed: {e}"));
                        format!("DECODE FAILED  {fmt:<10}")
                    }
                    Ok(rgba) => {
                        let reference = image::open(previews.join(&png)).expect("preview png").to_rgba8();
                        let (w, h) = (desc.width, desc.height);
                        if reference.dimensions() != (w, h) {
                            problems.push(format!("record {rec}: size {w}x{h}, preview {:?}", reference.dimensions()));
                            format!("SIZE DIFFERS   {fmt:<10}")
                        } else {
                            let refb = reference.as_raw();
                            let max = rgba.iter().zip(refb).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
                            let off = rgba.chunks(4).zip(refb.chunks(4)).filter(|(a, b)| a != b).count();
                            let verified = if layout.note.is_some() { "unverified" } else { "verified" };
                            if max == 0 {
                                format!("identical      {fmt:<10} {verified}")
                            } else {
                                problems.push(format!(
                                    "record {rec} {fmt} {w}x{h}: {off} of {} pixels differ, max channel diff {max}",
                                    w * h
                                ));
                                format!("DIFFERENT      {fmt:<10} {verified} (max diff {})", if max <= 3 { "<=3" } else { ">3" })
                            }
                        }
                    }
                }
            }
        };
        *tally.entry(key).or_default() += 1;
    }
    for (key, n) in &tally {
        println!("{n:6}  {key}");
    }
    // Large differences first; the many max-diff-1 lines are BC1/BC3 decoder rounding.
    problems.sort_by_key(|p| p.ends_with("max channel diff 1"));
    for p in problems.iter().take(40) {
        println!("  {p}");
    }
    if problems.len() > 40 {
        println!("  ... {} more", problems.len() - 40);
    }
    println!("{} records in {:.1?}", tally.values().sum::<usize>(), started.elapsed());
}

fn read_csv(path: &Path) -> Vec<HashMap<String, String>> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap_or("").split(',').collect();
    lines
        .filter(|l| !l.is_empty())
        .map(|l| header.iter().map(|h| h.to_string()).zip(l.split(',').map(str::to_owned)).collect())
        .collect()
}
