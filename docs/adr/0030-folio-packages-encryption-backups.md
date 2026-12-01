# ADR-0030: `.folio` packages, optional encryption, automatic backups, network isolation, macOS

Status: accepted (2026-12-01)

## Context

A project must move between computers as one file, be duplicated, be backed up automatically and
be restorable, without ever overwriting work and without any network. Students may want a
project file protected by a password. Folio must also build and run on macOS.

## Decision

### Container: one SQLite file

A `.folio` package is a SQLite database with two tables:

* `manifest(key, value)`: `format` (`folio.package/1`), `encryption` (`none` or
  `chacha20poly1305+argon2id` with salt, KDF parameters and a password verifier), and for
  unencrypted packages `index_sha256`.
* `entries(key, nonce, data)`: `index` (JSON: project id, name, export time, record event count and
  fingerprint, and per file its path, size and SHA-256) and one row per file: the project database
  (a consistent snapshot taken with SQLite's backup API, safe while the project is open) and every
  stored blob. The project's internal pre-migration backups are not included.

SQLite rather than zip: Folio already depends on rusqlite, a SQLite file is self-checking
(`PRAGMA integrity_check`), writes are atomic, and no archive-parsing code (path traversal, zip
bombs) is added. Paths inside are validated against a strict pattern (`project.sqlite`,
`blobs/aa/<64 hex>`).

### Export, import, duplicate

* Export writes `<dest>.part` beside the destination, syncs it and renames it into place; nothing is
  left behind on failure. The destination comes only from the system save dialog in Rust.
* Import unpacks into `projects/.staging/unpacked-*`, then checks: format version (newer → refused
  with "saved by a newer version"), exact set of entries (no missing, no extra), every file's
  SHA-256 and size, the index hash (unencrypted) or AEAD tags (encrypted), SQLite integrity, the
  record's hash chain (must verify, and match the index's event count and fingerprint), and a
  migration check. Only then does a host-only command (`project.import_unpacked`) adopt the folder.
* Never overwrite: if a project with the package's id exists, the import gets a new id; the name
  gets "(imported)" / "(restored)" / "(copy)" and a number if needed.
* `project.duplicate` copies the folder (database by backup API, blobs byte for byte) under a new id.
* The record keeps `project.exported`, `project.imported`, `project.duplicated`,
  `project.backed_up` with the file name only, never a folder and never a password.

### Encryption (optional, per export)

Argon2id (64 MiB, 3 passes, 1 lane, 16-byte random salt) derives a 256-bit key; each entry is
sealed with ChaCha20-Poly1305 using a random 96-bit nonce and the entry key as associated data,
so entries cannot be swapped. A sealed verifier distinguishes "wrong password" from "damaged".
Keys and passwords are held in `Zeroizing` buffers and wiped on drop. Passwords are function
arguments only: never in a command payload, the audit record, a log line or settings.

### Threat model (honest)

Protects against:
* accidental damage and truncation of a package (refused, with a reason; nothing written);
* naive edits to an unencrypted package (any changed byte fails a hash) and forged history inside
  the packaged database even when the forger recomputes file hashes and the index (the record's
  hash chain breaks);
* reading or altering an encrypted package without its password: contents, project name and file
  list are hidden and authenticated.

Does not protect against:
* a careful forger of an **unencrypted** package who rewrites the history and recomputes the whole
  hash chain, file hashes and index. There is no signing key; integrity without a password means
  "consistent", not "authentic";
* weak passwords (Argon2id slows guessing; it cannot make "password1" strong). The UI asks for at
  least 8 characters;
* the project's live data on this computer: it is **not** encrypted at rest; it relies on the
  operating system's account protection and disk encryption. Backups are unencrypted too (they are
  made unattended and cannot ask for a password);
* malware running as the user, which can read the window's memory while a password is typed.

### Automatic backups

Settings `backups` (enabled, 1–720 hours, keep 1–100; default on, 24 h, 7). A background thread
checks every 10 minutes (first after 90 s). A project is due when it has never been backed up, or
the interval has passed **and** its record fingerprint differs from the newest backup's. Backups go
to `<data>/backups/projects/<id>/<ms>.folio`, older ones beyond `keep` are removed. Each can be
verified (full unpack to a scratch folder: every hash, SQLite integrity, the chain) and restored
as a new project beside the live one.

### Network isolation

Setting `network.strict_isolation`, on by default; `network.status` feeds the offline indicator
(strict flag, outbound requests: always 0, loopback services running). Folio has no outbound HTTP
client at all; this is proven by `app/tests/network.rs`: no HTTP client crate in any manifest, a
CSP allowing only Folio, no network/shell/fs capability, and a source scan showing the only
sockets in Folio's code are the model server's, on 127.0.0.1, and that nothing resolves host
names. Strict isolation therefore records the student's choice and is what future features that
could reach a network (none exist) must check first; turning it off enables nothing today.

### macOS

PDFium for macOS arm64 and x64 is pinned from the pypdfium2 5.13.0 wheels (wheel SHA-256 from
PyPI's JSON metadata, dylib SHA-256 from the wheel). Child processes on macOS get a kernel CPU
limit (`RLIMIT_CPU`) and never start orphaned. **Not available on macOS:** an enforced memory limit
(macOS does not enforce `RLIMIT_AS`/`RLIMIT_DATA`) and a parent-death signal, so a model server can
outlive a force-quit Folio (it remains loopback-only and key-protected). The bundled model server
is not yet built for macOS; CI on macOS (Apple silicon and Intel) runs lint and every test that
does not need it.

## Consequences

* One file per project; round-trip is exact (every row, every blob byte; chain verifies).
* A refused package leaves nothing behind; an import never replaces existing work.
* macOS code is type-checked only by CI (the cloud workspace cannot install the macOS target).
