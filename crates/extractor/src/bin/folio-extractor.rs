//! Stand-alone extractor process (tests and tools). The desktop app runs the same code as
//! `folio --extract`, so only one executable ships.
fn main() {
    let code = extractor::serve(std::io::stdin().lock(), std::io::stdout().lock());
    std::process::exit(code);
}
