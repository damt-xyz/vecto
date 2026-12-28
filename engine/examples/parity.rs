//! Runs a job list through the engine, to compare its output with another version's.
//! `parity <jobs>`: one job per line, `picture.raw|out.svg|options`; a raw picture is its width
//! and height as little-endian i32 followed by RGBA bytes.
//! `parity --numbers <file>`: checks number formatting against reference lines.

use vecto_engine::options::{Detail, Options, PaletteMode, Style};
use vecto_engine::{Cancel, Image, number, svg, trace};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args[0] == "--numbers" {
        return numbers(&args[1]);
    }
    for job in std::fs::read_to_string(&args[0]).expect("job list").lines() {
        let f: Vec<&str> = job.split('|').collect();
        let raw = std::fs::read(f[0]).expect("picture");
        let side = |at: usize| i32::from_le_bytes(raw[at..at + 4].try_into().unwrap()) as usize;
        let img = Image::new(side(0), side(4), raw[8..].to_vec()).expect("raw picture");
        let clock = std::time::Instant::now();
        let r = trace(&img, &options(f[2]), Cancel::never(), None).expect("never cancelled");
        let ms = clock.elapsed().as_millis();
        std::fs::write(f[1], svg::write(&r.document)).expect("output");
        let labels = r.labels.iter().fold(14695981039346656037u64, |h, &l| (h ^ l as u32 as u64).wrapping_mul(1099511628211)); // FNV-1a
        let (d, doc) = (&r.diagnostics, &r.document);
        println!(
            "{} {ms} ms labels={labels:016X} regions={} strokes={} nodes={} chains={} rows={} fades={} noisy={} textured={} [{} {} {} {}]",
            f[1].rsplit(['/', '\\']).next().unwrap(),
            doc.regions.len(),
            doc.strokes.len(),
            d.node_count,
            d.chain_count,
            d.text_rows,
            d.gradient_count,
            d.params.noisy,
            d.params.textured,
            d.palette_ms,
            d.segment_ms,
            d.boundary_ms,
            d.fit_ms
        );
    }
}

fn options(text: &str) -> Options {
    let mut o = Options::default();
    for a in text.split_whitespace() {
        let (k, v) = a.split_once('=').unwrap_or((a, ""));
        match k {
            "colors" => {
                o.palette_mode = PaletteMode::FixedCount;
                o.color_count = v.parse().unwrap();
            }
            "max" => o.max_colors = v.parse().unwrap(),
            "style" => {
                o.style = match v {
                    "crisp" => Style::Crisp,
                    "blended" => Style::Blended,
                    "photo" => Style::Photo,
                    "lineart" => Style::LineArt,
                    _ => Style::Auto,
                }
            }
            "detail" => {
                o.detail = match v {
                    "low" => Detail::Low,
                    "high" => Detail::High,
                    _ => Detail::Medium,
                }
            }
            "flat" => o.gradients = false,
            "polygon" => o.curve_fitting = false,
            "epsilon" => o.polygon_epsilon = v.parse().unwrap(),
            "seed" => o.seed = v.parse().unwrap(),
            _ => panic!("unknown option {k}"),
        }
    }
    o
}

fn numbers(path: &str) {
    let (mut all, mut wrong) = (0, 0);
    for line in std::fs::read_to_string(path).expect("reference").lines() {
        let f: Vec<&str> = line.split(' ').collect();
        let v = f64::from_bits(f[0].parse::<i64>().unwrap() as u64);
        for (want, min, max) in [(f[1], 2, 2), (f[2], 0, 4), (f[3], 1, 15), (f[4], 0, 3)] {
            let mut got = String::new();
            number::write(&mut got, v, min, max);
            all += 1;
            if got != want {
                wrong += 1;
                if wrong <= 12 {
                    println!("{v:e} {min}..{max}: want {want}, got {got}");
                }
            }
        }
    }
    println!("{all} numbers, {wrong} wrong");
}
