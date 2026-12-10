//! Seeded synthetic trace generator.
//! usage: gen <ascii|sgr|utf8|cursor> <size_mib> <out_file>
use std::io::Write;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn range(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() != 4 {
        eprintln!("usage: gen <ascii|sgr|utf8|cursor> <size_mib> <out_file>");
        std::process::exit(2);
    }
    let kind = a[1].as_str();
    let target = a[2].parse::<usize>().expect("size_mib") << 20;
    let mut out = std::io::BufWriter::new(std::fs::File::create(&a[3]).expect("create"));
    let mut r = Rng(0x9E3779B97F4A7C15);
    let mut n = 0usize;
    let cjk = ['日', '本', '語', 'é', 'ü', 'ß', '漢', '字', '😀', '🎉'];
    while n < target {
        let mut line = String::new();
        let len = 20 + r.range(60) as usize;
        match kind {
            "ascii" => {
                for _ in 0..len {
                    line.push((b' ' + r.range(95) as u8) as char);
                }
                line.push_str("\r\n");
            }
            "sgr" => {
                let mut left = len;
                while left > 0 {
                    let w = (1 + r.range(10) as usize).min(left);
                    line.push_str(&format!("\x1b[38;5;{}m", r.range(256)));
                    if r.range(4) == 0 {
                        line.push_str("\x1b[1m");
                    }
                    for _ in 0..w {
                        line.push((b'a' + r.range(26) as u8) as char);
                    }
                    line.push_str("\x1b[0m");
                    left -= w;
                }
                line.push_str("\r\n");
            }
            "utf8" => {
                for _ in 0..len {
                    if r.range(3) == 0 {
                        line.push(cjk[r.range(cjk.len() as u64) as usize]);
                    } else {
                        line.push((b'a' + r.range(26) as u8) as char);
                    }
                }
                line.push_str("\r\n");
            }
            "cursor" => {
                for _ in 0..len / 4 {
                    line.push_str(&format!(
                        "\x1b[{};{}H{}",
                        1 + r.range(50),
                        1 + r.range(180),
                        (b'a' + r.range(26) as u8) as char
                    ));
                }
            }
            _ => {
                eprintln!("unknown kind {kind}");
                std::process::exit(2);
            }
        }
        out.write_all(line.as_bytes()).unwrap();
        n += line.len();
    }
    out.flush().unwrap();
    eprintln!("wrote {n} bytes");
}
