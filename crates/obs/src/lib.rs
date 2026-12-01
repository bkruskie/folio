//! Local structured logging with redaction (ADR-0016).
//!
//! Every formatted log line passes through [`redact_line`] before it is written, so a
//! careless `tracing` call cannot leak record text, prompts or file paths into the log:
//!
//! * values of sensitive JSON fields (`prompt`, `text`, `content`, `body`, `path`, `file`,
//!   `quote`, `query`, `excerpt`) are replaced with `"[redacted]"`;
//! * Windows (`C:\…`, `\\server\…`) and Unix home paths anywhere in a line are replaced;
//! * e-mail addresses are replaced.
//!
//! Logs are JSON lines with timestamps, levels, targets and any `correlation_id` field.
//! Nothing here sends data anywhere.

use std::io::{self, Write};
use std::sync::OnceLock;

use regex::Regex;
use tracing_subscriber::fmt::MakeWriter;

const SENSITIVE_FIELDS: &[&str] = &[
    "prompt", "text", "content", "body", "path", "file", "quote", "query", "excerpt",
];

fn patterns() -> &'static [(Regex, &'static str)] {
    static P: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    P.get_or_init(|| {
        let fields = SENSITIVE_FIELDS.join("|");
        let compile =
            |re: &str| Regex::new(re).unwrap_or_else(|e| panic!("invalid built-in regex {re}: {e}"));
        vec![
            // "prompt":"…" (JSON string value, honouring escaped quotes)
            (
                compile(&format!(r#""({fields})"\s*:\s*"(?:[^"\\]|\\.)*""#)),
                r#""$1":"[redacted]""#,
            ),
            // Windows drive paths (as they appear JSON-escaped or raw) and UNC paths
            (compile(r#"[A-Za-z]:(?:\\\\|\\|/)[^\s"',;]*"#), "[path]"),
            (
                compile(r#"\\\\\\\\[^\s"',;]+|\\\\[A-Za-z0-9._-]+\\[^\s"',;]*"#),
                "[path]",
            ),
            // Unix home and temp paths
            (
                compile(r#"/(?:home|Users|root|tmp|var/folders)/[^\s"',;]*"#),
                "[path]",
            ),
            // e-mail addresses
            (
                compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}"),
                "[email]",
            ),
        ]
    })
}

/// Redact one formatted log line.
pub fn redact_line(line: &str) -> String {
    let mut out = line.to_string();
    for (re, rep) in patterns() {
        out = re.replace_all(&out, *rep).into_owned();
    }
    out
}

/// A writer that redacts each complete line before passing it on.
pub struct RedactingWriter<W: Write> {
    inner: W,
    buf: Vec<u8>,
}

impl<W: Write> RedactingWriter<W> {
    pub fn new(inner: W) -> Self {
        Self {
            inner,
            buf: Vec::new(),
        }
    }
    fn flush_lines(&mut self) -> io::Result<()> {
        while let Some(pos) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=pos).collect();
            let text = String::from_utf8_lossy(&line);
            self.inner.write_all(redact_line(&text).as_bytes())?;
        }
        Ok(())
    }
}

impl<W: Write> Write for RedactingWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        self.flush_lines()?;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        if !self.buf.is_empty() {
            let text = String::from_utf8_lossy(&self.buf).into_owned();
            self.buf.clear();
            self.inner.write_all(redact_line(&text).as_bytes())?;
        }
        self.inner.flush()
    }
}

impl<W: Write> Drop for RedactingWriter<W> {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

/// `MakeWriter` adapter so the redacting writer can back a `tracing` subscriber.
#[derive(Clone)]
pub struct Redacted<M>(pub M);

impl<'a, M> MakeWriter<'a> for Redacted<M>
where
    M: MakeWriter<'a>,
{
    type Writer = RedactingWriter<M::Writer>;
    fn make_writer(&'a self) -> Self::Writer {
        RedactingWriter::new(self.0.make_writer())
    }
}

/// Build a JSON subscriber writing redacted lines to `make_writer`.
pub fn subscriber<M>(make_writer: M) -> impl tracing::Subscriber + Send + Sync
where
    M: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    tracing_subscriber::fmt()
        .json()
        .with_current_span(true)
        .with_target(true)
        .with_writer(Redacted(make_writer))
        .finish()
}

/// Size-rotating log file: `<name>.log`, `<name>.log.1` … `<name>.log.<keep-1>`.
/// Defaults per ADR-0016: 10 files × 10 MB.
#[derive(Clone)]
pub struct RotatingFile {
    inner: std::sync::Arc<std::sync::Mutex<RotState>>,
}

struct RotState {
    path: std::path::PathBuf,
    file: std::fs::File,
    size: u64,
    max_bytes: u64,
    keep: usize,
}

impl RotatingFile {
    pub fn open(dir: &std::path::Path, name: &str, max_bytes: u64, keep: usize) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(format!("{name}.log"));
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)?;
        let size = file.metadata()?.len();
        Ok(Self {
            inner: std::sync::Arc::new(std::sync::Mutex::new(RotState {
                path,
                file,
                size,
                max_bytes,
                keep: keep.max(1),
            })),
        })
    }
}

impl RotState {
    fn rotate(&mut self) -> io::Result<()> {
        let name = |i: usize| std::path::PathBuf::from(format!("{}.{i}", self.path.display()));
        let _ = std::fs::remove_file(name(self.keep - 1));
        for i in (1..self.keep - 1).rev() {
            let _ = std::fs::rename(name(i), name(i + 1));
        }
        if self.keep > 1 {
            std::fs::rename(&self.path, name(1))?;
        }
        self.file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&self.path)?;
        self.size = 0;
        Ok(())
    }
}

impl Write for RotatingFile {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let mut st = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("log lock poisoned"))?;
        if st.size > 0 && st.size + data.len() as u64 > st.max_bytes {
            st.rotate()?;
        }
        st.file.write_all(data)?;
        st.size += data.len() as u64;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner
            .lock()
            .map_err(|_| io::Error::other("log lock poisoned"))?
            .file
            .flush()
    }
}

impl<'a> MakeWriter<'a> for RotatingFile {
    type Writer = RotatingFile;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn rotating_file_keeps_bounded_history() {
        let dir = std::env::temp_dir().join(format!("obs-rot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut f = RotatingFile::open(&dir, "folio", 100, 3).expect("open");
        for i in 0..50 {
            writeln!(f, "line {i:03} padding padding").expect("write");
        }
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .expect("dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, vec!["folio.log", "folio.log.1", "folio.log.2"]);
        for n in &names {
            assert!(std::fs::metadata(dir.join(n)).expect("meta").len() <= 100);
        }
        let newest = std::fs::read_to_string(dir.join("folio.log")).expect("read");
        assert!(newest.contains("line 049"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn redacts_sensitive_fields_paths_and_emails() {
        let line = r#"{"fields":{"message":"step done","prompt":"Summarize \"Q3\" for brett","path":"C:\\Users\\brett\\x.pdf","correlation_id":"cor_1"},"user":"a.b@example.com"}"#;
        let out = redact_line(line);
        assert!(!out.contains("Summarize"), "{out}");
        assert!(!out.contains("brett"), "{out}");
        assert!(!out.contains("example.com"), "{out}");
        assert!(out.contains(r#""prompt":"[redacted]""#), "{out}");
        assert!(out.contains("cor_1"), "correlation ids must survive: {out}");
        assert!(out.contains("step done"), "{out}");
    }

    #[test]
    fn redacts_paths_inside_free_text() {
        for (input, leaked) in [
            (
                "failed to open C:\\Users\\Brett\\Documents\\Folio Projects\\a.pdf now",
                "Brett",
            ),
            ("failed to open /home/brett/projects/a.pdf now", "brett"),
            ("share at \\\\fileserver\\finance\\q3.xlsx failed", "finance"),
        ] {
            let out = redact_line(input);
            assert!(!out.contains(leaked), "{input} -> {out}");
            assert!(out.contains("[path]"), "{out}");
        }
    }

    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<u8>>>);
    impl Write for Sink {
        fn write(&mut self, d: &[u8]) -> io::Result<usize> {
            self.0
                .lock()
                .map_err(|_| io::Error::other("poisoned"))?
                .extend_from_slice(d);
            Ok(d.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl<'a> MakeWriter<'a> for Sink {
        type Writer = Sink;
        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[test]
    fn end_to_end_tracing_output_is_redacted_json() {
        let sink = Sink::default();
        let sub = subscriber(sink.clone());
        tracing::subscriber::with_default(sub, || {
            tracing::info!(
                correlation_id = "cor_42",
                prompt = "Secret question about Northwind",
                path = "/home/brett/a.pdf",
                "model step finished"
            );
        });
        let raw = String::from_utf8(sink.0.lock().expect("lock").clone()).expect("utf8");
        let line = raw.lines().next().expect("one line");
        let v: serde_json::Value = serde_json::from_str(line).expect("still valid JSON");
        assert_eq!(v["fields"]["prompt"], "[redacted]");
        assert_eq!(v["fields"]["path"], "[redacted]");
        assert_eq!(v["fields"]["correlation_id"], "cor_42");
        assert!(!raw.contains("Northwind") && !raw.contains("brett"), "{raw}");
    }
}
