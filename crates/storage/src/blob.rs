use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::{Result, StorageError};

/// Reference to stored bytes: their SHA-256 (lowercase hex) and size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobRef {
    pub sha256: String,
    pub size: u64,
}

/// Content-addressed, write-once store. Layout: `<root>/<aa>/<full-hash>`.
/// Identical bytes are stored once; files are read-only after write; every read re-verifies.
pub struct BlobStore {
    root: PathBuf,
}

impl BlobStore {
    pub fn open(root: &Path) -> Result<Self> {
        fs::create_dir_all(root.join("tmp"))?;
        Ok(Self {
            root: root.to_path_buf(),
        })
    }

    /// Remove temporary files left by an interrupted copy (a crash mid-import). Only files not
    /// written to for `older_than` are removed, so a copy still in progress is never touched.
    /// Returns how many were removed.
    pub fn clean_tmp(&self, older_than: std::time::Duration) -> usize {
        let Ok(entries) = fs::read_dir(self.root.join("tmp")) else {
            return 0;
        };
        let now = std::time::SystemTime::now();
        let mut n = 0;
        for e in entries.flatten() {
            let stale = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .is_some_and(|age| age >= older_than);
            if stale && fs::remove_file(e.path()).is_ok() {
                n += 1;
            }
        }
        n
    }

    /// Store bytes from memory.
    pub fn put_bytes(&self, bytes: &[u8]) -> Result<BlobRef> {
        self.put_reader(bytes)
    }

    /// Stream a file into the store, hashing while copying (never loads it whole).
    pub fn put_file(&self, src: &Path) -> Result<BlobRef> {
        self.put_reader(File::open(src)?)
    }

    fn put_reader(&self, reader: impl Read) -> Result<BlobRef> {
        self.put_reader_with_progress(reader, |_| true)
    }

    /// Stream bytes in, calling `progress(bytes_so_far)` after each chunk. If `progress` returns
    /// false the copy stops with [`StorageError::Cancelled`] and nothing is stored: the temporary
    /// file is removed, so an interrupted copy never leaves a partial blob.
    pub fn put_reader_with_progress(
        &self,
        mut reader: impl Read,
        mut progress: impl FnMut(u64) -> bool,
    ) -> Result<BlobRef> {
        let mut tmp = tempfile::NamedTempFile::new_in(self.root.join("tmp"))?;
        let mut hasher = Sha256::new();
        let mut size = 0u64;
        // 1 MiB: far fewer system calls than small chunks (they cost most on Windows, where
        // every write may also pass through the antivirus filter).
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            tmp.write_all(&buf[..n])?;
            size += n as u64;
            if !progress(size) {
                return Err(StorageError::Cancelled);
            }
        }
        tmp.as_file().sync_all()?;
        let sha256 = hex::encode(hasher.finalize());
        let dest = self.path_for(&sha256)?;
        if dest.exists() {
            // Deduplicate; the temporary copy is removed when `tmp` drops.
            return Ok(BlobRef { sha256, size });
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        match tmp.persist_noclobber(&dest) {
            Ok(file) => {
                drop(file);
                let mut perms = fs::metadata(&dest)?.permissions();
                perms.set_readonly(true);
                fs::set_permissions(&dest, perms)?;
            }
            // Another writer stored identical bytes first: that copy is equally valid.
            Err(e) if dest.exists() => drop(e),
            Err(e) => return Err(e.error.into()),
        }
        Ok(BlobRef { sha256, size })
    }

    /// Read and verify. Returns `BlobTampered` if the bytes no longer match the hash.
    pub fn read(&self, sha256: &str) -> Result<Vec<u8>> {
        let path = self.path_for(sha256)?;
        let bytes = fs::read(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => StorageError::BlobMissing(sha256.to_string()),
            _ => e.into(),
        })?;
        if hex::encode(Sha256::digest(&bytes)) != sha256 {
            return Err(StorageError::BlobTampered(sha256.to_string()));
        }
        Ok(bytes)
    }

    pub fn exists(&self, sha256: &str) -> Result<bool> {
        Ok(self.path_for(sha256)?.exists())
    }

    /// Path for a hash. Validates the hash so no caller can reach outside the store.
    pub fn path_for(&self, sha256: &str) -> Result<PathBuf> {
        if sha256.len() != 64
            || !sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(StorageError::InvalidHash);
        }
        Ok(self.root.join(&sha256[..2]).join(sha256))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, BlobStore) {
        let d = tempfile::tempdir().expect("tempdir");
        let s = BlobStore::open(&d.path().join("blobs")).expect("open");
        (d, s)
    }

    #[test]
    fn round_trip_and_known_hash() {
        let (_d, s) = store();
        let r = s.put_bytes(b"hello").expect("put");
        assert_eq!(
            r.sha256,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(r.size, 5);
        assert_eq!(s.read(&r.sha256).expect("read"), b"hello");
    }

    #[test]
    fn duplicates_are_stored_once() {
        let (d, s) = store();
        let a = s.put_bytes(b"same bytes").expect("a");
        let b = s.put_bytes(b"same bytes").expect("b");
        assert_eq!(a, b);
        let files: usize = fs::read_dir(d.path().join("blobs").join(&a.sha256[..2]))
            .expect("dir")
            .count();
        assert_eq!(files, 1);
        assert_eq!(
            fs::read_dir(d.path().join("blobs/tmp")).expect("tmp").count(),
            0,
            "no temp files left"
        );
    }

    #[test]
    fn blobs_are_read_only_and_tampering_is_detected() {
        let (_d, s) = store();
        let r = s.put_bytes(b"original").expect("put");
        let p = s.path_for(&r.sha256).expect("path");
        assert!(fs::metadata(&p).expect("meta").permissions().readonly());
        let mut perms = fs::metadata(&p).expect("meta").permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&p, perms).expect("chmod");
        fs::write(&p, b"altered").expect("tamper");
        assert!(matches!(s.read(&r.sha256), Err(StorageError::BlobTampered(_))));
    }

    #[test]
    fn a_cancelled_copy_stores_nothing_and_leaves_no_temp_file() {
        let (d, s) = store();
        let data = vec![7u8; 3 << 20]; // three 1 MiB chunks
        let mut calls = 0;
        let r = s.put_reader_with_progress(&data[..], |n| {
            calls += 1;
            n < 3 << 19 // stop part-way, after the second chunk
        });
        assert!(matches!(r, Err(StorageError::Cancelled)));
        assert!(calls >= 2);
        assert_eq!(fs::read_dir(d.path().join("blobs/tmp")).expect("tmp").count(), 0);
        assert!(!s.exists(&hex::encode(Sha256::digest(&data))).expect("exists"));
    }

    #[test]
    fn stale_temp_files_are_cleaned_but_fresh_ones_are_not() {
        let (d, s) = store();
        fs::write(d.path().join("blobs/tmp/left-by-crash"), b"partial").expect("write");
        assert_eq!(
            s.clean_tmp(std::time::Duration::from_secs(600)),
            0,
            "too recent to be abandoned"
        );
        assert_eq!(s.clean_tmp(std::time::Duration::ZERO), 1);
    }

    #[test]
    fn streams_large_files_with_correct_hash() {
        let (d, s) = store();
        let src = d.path().join("big.bin");
        let data: Vec<u8> = (0..5_000_000u32).map(|i| (i % 251) as u8).collect();
        fs::write(&src, &data).expect("write");
        let r = s.put_file(&src).expect("put_file");
        assert_eq!(r.size, 5_000_000);
        assert_eq!(r.sha256, hex::encode(Sha256::digest(&data)));
    }

    #[test]
    fn rejects_hashes_that_could_escape_the_store() {
        let (_d, s) = store();
        for bad in [
            "../../etc/passwd",
            "ABCDEF",
            &"g".repeat(64),
            &format!("{}/x", "a".repeat(62)),
        ] {
            assert!(matches!(s.path_for(bad), Err(StorageError::InvalidHash)), "{bad}");
        }
        assert!(matches!(
            s.read(&"0".repeat(64)),
            Err(StorageError::BlobMissing(_))
        ));
    }
}
