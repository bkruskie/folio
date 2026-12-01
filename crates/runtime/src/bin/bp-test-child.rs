//! Helper child process for the runtime crate's tests. Not shipped.
use std::io::{Read, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let n = |i: usize| args.get(i).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    match args.first().map(String::as_str) {
        Some("echo") => {
            let mut buf = Vec::new();
            let _ = std::io::stdin().read_to_end(&mut buf);
            let _ = std::io::stdout().write_all(&buf);
        }
        Some("supervise") => {
            // Supervise a long sleeper, report its pid, then wait to be killed by the test.
            let me = std::env::current_exe().unwrap_or_default();
            let sup = runtime::Supervisor::start(
                move || {
                    let mut c = std::process::Command::new(&me);
                    c.args(["sleep", "60000"]);
                    c
                },
                runtime::RestartPolicy::default(),
            );
            let pid = loop {
                if let Some(p) = sup.pid() {
                    break p;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            };
            println!("{pid}");
            let _ = std::io::stdout().flush();
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
        Some("sleep") => std::thread::sleep(std::time::Duration::from_millis(n(1))),
        Some("spam") => {
            let chunk = vec![b'x'; 64 * 1024];
            let mut out = std::io::stdout();
            for _ in 0..(n(1) / chunk.len() as u64 + 1) {
                if out.write_all(&chunk).is_err() {
                    break;
                }
            }
        }
        Some("fail") => {
            eprintln!("helper refused: {}", args.get(1).cloned().unwrap_or_default());
            std::process::exit(3);
        }
        Some("alloc") => {
            // Commit and touch n(1) MiB.
            let mut blocks = Vec::new();
            for _ in 0..n(1) {
                let mut b = vec![0u8; 1024 * 1024];
                for i in (0..b.len()).step_by(4096) {
                    b[i] = 1;
                }
                blocks.push(b);
            }
            println!("allocated {}", blocks.len());
        }
        Some("spawn") => {
            let me = std::env::current_exe().unwrap_or_default();
            match std::process::Command::new(me).arg("sleep").arg("10").spawn() {
                Ok(mut c) => {
                    let _ = c.kill();
                    println!("spawned");
                }
                Err(_) => {
                    println!("spawn refused");
                    std::process::exit(4);
                }
            }
        }
        _ => std::process::exit(2),
    }
}
