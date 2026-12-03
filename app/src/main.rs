// No console window behind the app in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Extractor mode: a limited child process that turns bytes on stdin into text on stdout.
    // Checked before anything else starts (no window, no database, no logging).
    if std::env::args().nth(1).as_deref() == Some(folio_app::extract::EXTRACT_ARG) {
        // `--extract --file <request>`: the file itself is stdin (encyclopedias, packs).
        let code = if std::env::args().nth(2).as_deref() == Some(extractor::FILE_ARG) {
            match extractor::stdin_file() {
                Ok(f) => extractor::serve_file(
                    &std::env::args().nth(3).unwrap_or_default(),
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
    folio_app::run();
}
