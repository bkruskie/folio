//! Stand-alone extractor process (tests and tools). The desktop app runs the same code as
//! `folio --extract`, so only one executable ships.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = if args.first().map(String::as_str) == Some(extractor::FILE_ARG) {
        match extractor::stdin_file() {
            Ok(f) => extractor::serve_file(
                args.get(1).map(String::as_str).unwrap_or(""),
                f,
                std::io::stdout().lock(),
            ),
            Err(_) => 2,
        }
    } else {
        extractor::serve(std::io::stdin().lock(), std::io::stdout().lock())
    };
    std::process::exit(code);
}
