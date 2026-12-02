
use std::error::Error;
use std::fs;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    let dir = Path::new("resource_dumps");
    let mut results = Vec::new();

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();

        if path.extension().and_then(|s| s.to_str()) != Some("bin") {
            continue;
        }

        let data = fs::read(&path)?;

        let mut counts = [0usize; 256];

        for &byte in &data {
            counts[byte as usize] += 1;
        }

        let unique_values = counts.iter().filter(|&&n| n > 0).count();

        let most_common = counts.iter().copied().max().unwrap_or(0);
        let dominant_percent =
            most_common as f64 * 100.0 / data.len() as f64;

        results.push((
            path.file_name().unwrap().to_string_lossy().to_string(),
            data.len(),
            unique_values,
            dominant_percent,
        ));
    }

    results.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| a.3.total_cmp(&b.3))
    });

    println!("Most varied resources:");

    for (name, size, unique, dominant) in results.iter().take(30) {
        println!(
            "{:<42} size={:<10} unique_bytes={:<3} dominant={:.1}%",
            name, size, unique, dominant
        );
    }

    Ok(())
}
