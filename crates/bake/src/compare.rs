//! `bake --compare A B`: decoded-byte diff of two `.bake.bin` files, section by section.

use assets::container;

const SKIPPED_HEADER: [&str; 4] = ["sections", "neutral_key", "source_key", "vis_every"];

fn first_diff(a: &[u8], b: &[u8]) -> Option<usize> {
    a.iter().zip(b).position(|(x, y)| x != y).or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len())))
}

/// Prints every difference; true when nothing differs.
pub fn compare(a: &[u8], b: &[u8]) -> Result<bool, String> {
    let ((ha, sa), (hb, sb)) = (container::read(a)?, container::read(b)?);
    let mut same = true;
    for (k, v) in ha.as_object().ok_or("header")? {
        if !SKIPPED_HEADER.contains(&k.as_str()) && hb[k] != *v {
            println!("header {k}: {v} vs {}", hb[k]);
            same = false;
        }
    }
    for (name, ra) in &sa {
        let Some((_, rb)) = sb.iter().find(|(n, _)| n == name) else {
            println!("{name}: missing in B");
            same = false;
            continue;
        };
        match first_diff(ra, rb) {
            None => println!("{name}: identical ({} bytes)", ra.len()),
            Some(i) => {
                same = false;
                let differing = ra.iter().zip(rb).filter(|(x, y)| x != y).count();
                println!("{name}: DIFFERS first at byte {i} ({} vs {}), {differing} bytes differ, lengths {} vs {}", ra.get(i).map_or(-1, |&v| v as i32), rb.get(i).map_or(-1, |&v| v as i32), ra.len(), rb.len());
            }
        }
    }
    Ok(same)
}
