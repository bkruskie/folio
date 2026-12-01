// No console window behind the app in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Extractor mode: a limited child process that turns bytes on stdin into text on stdout.
    // Checked before anything else starts (no window, no database, no logging).
    if std::env::args().nth(1).as_deref() == Some(folio_app::extract::EXTRACT_ARG) {
        let code = extractor::serve(std::io::stdin().lock(), std::io::stdout().lock());
        std::process::exit(code);
    }
    folio_app::run();
}
