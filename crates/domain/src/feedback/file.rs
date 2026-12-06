//! The `.folio-feedback` file (ADR-0070): the instructor's feedback on one submission, signed with
//! the instructor's Ed25519 key and bound to the submission's project id and record fingerprint,
//! optionally sealed with a password.
//!
//! On disk it is one JSON object:
//!
//! * open: `{ "format": "folio.feedback/1", "sealed": false, "content": "<JSON text>",
//!   "signature": "<hex>" }`;
//! * sealed: `{ "format": "folio.feedback/1", "sealed": true, "salt": "<hex>", "nonce": "<hex>",
//!   "data": "<base64>" }`, where `data` is the open object's `content` and `signature` sealed
//!   with ChaCha20-Poly1305 under a key derived from the password with Argon2id (64 MiB, 3
//!   passes; as `.folio` packages, ADR-0030).
//!
//! The signature is over `folio.feedback/1` and the content's exact bytes, each length-prefixed.
//! The content names the instructor's public key; whether that key is the instructor's is for
//! the reader to compare (the fingerprint is shown and recorded), and a later file from the same
//! instructor with another key is refused in a project that already holds their feedback.

use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::rubric::Rubric;

/// The format this build writes and reads.
pub const FORMAT: &str = "folio.feedback/1";
/// The file extension.
pub const EXTENSION: &str = "folio-feedback";
/// Largest file read.
pub const MAX_FILE: usize = 8 * 1024 * 1024;
const KDF_MEMORY_KIB: u32 = 64 * 1024;
const KDF_PASSES: u32 = 3;
/// Shortest password a new sealed file accepts.
pub const MIN_PASSWORD: usize = 8;
const MAX_PASSWORD: usize = 1024;

/// Who wrote the feedback, as the file names them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instructor {
    pub person_id: String,
    pub name: String,
    pub public_key: String,
}

/// A comment on words of the paper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileComment {
    pub id: String,
    pub document_id: String,
    pub segment_id: String,
    pub start: u32,
    pub end: u32,
    pub quote: String,
    pub text: String,
    #[serde(default)]
    pub kind: Option<String>,
    /// When the instructor last changed its words (ADR-0073). Covered by the signature like
    /// everything else; absent when never edited (older files read the same).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_at: Option<i64>,
}

/// What an instructor's highlight means (editable by the instructor).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meaning {
    pub id: String,
    pub label: String,
    /// The comment kind it is shown as: `praise`, `suggestion`, `question` or `must_fix`.
    pub tone: String,
}

/// Words the instructor highlighted, with what the highlight means.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileHighlight {
    pub id: String,
    pub document_id: String,
    pub segment_id: String,
    pub start: u32,
    pub end: u32,
    pub quote: String,
    pub meaning: Meaning,
    #[serde(default)]
    pub note: String,
    /// When the instructor last changed the note (ADR-0073).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_at: Option<i64>,
}

/// A question for the student the instructor chose to send (from a suggestion or their own).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileQuestion {
    pub id: String,
    pub text: String,
}

/// Everything in a feedback file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Content {
    pub format: String,
    /// The submission: its project and its record's fingerprint and length when reviewed.
    pub project_id: String,
    pub fingerprint: String,
    pub events: u64,
    #[serde(default)]
    pub title: String,
    pub instructor: Instructor,
    pub made_at: i64,
    #[serde(default)]
    pub comments: Vec<FileComment>,
    #[serde(default)]
    pub highlights: Vec<FileHighlight>,
    #[serde(default)]
    pub rubric: Option<Rubric>,
    #[serde(default)]
    pub questions: Vec<FileQuestion>,
}

/// The signed form: content as text and the signature over it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signed {
    pub content: String,
    pub signature: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Outer {
    format: String,
    sealed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signature: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    salt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nonce: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data: Option<String>,
}

/// Why a file could not be read. Every message is a sentence for the reader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileError {
    NeedsPassword,
    WrongPassword,
    Refused(String),
}

impl FileError {
    pub fn summary(&self) -> String {
        match self {
            Self::NeedsPassword => {
                "This feedback file is sealed with a password. Enter it to open the file.".into()
            }
            Self::WrongPassword => {
                "That password does not open this feedback file. Nothing was changed.".into()
            }
            Self::Refused(s) => s.clone(),
        }
    }
}

fn refused(s: &str) -> FileError {
    FileError::Refused(s.to_string())
}

/// The bytes the signature is over.
pub fn message(content: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len() + 40);
    for part in [FORMAT, content] {
        out.extend_from_slice(&(part.len() as u64).to_le_bytes());
        out.extend_from_slice(part.as_bytes());
    }
    out
}

fn cipher(password: &str, salt: &[u8]) -> Result<ChaCha20Poly1305, FileError> {
    if password.is_empty() || password.len() > MAX_PASSWORD {
        return Err(refused("A password needs 1 to 1024 characters."));
    }
    let params = argon2::Params::new(KDF_MEMORY_KIB, KDF_PASSES, 1, Some(32))
        .map_err(|_| refused("The encryption settings are invalid."))?;
    let kdf = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    kdf.hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|_| refused("The password could not be used."))?;
    Ok(ChaCha20Poly1305::new(Key::from_slice(key.as_ref())))
}

/// Write a signed feedback file's bytes, sealed when a password is given.
pub fn write(signed: &Signed, password: Option<&str>) -> Result<Vec<u8>, FileError> {
    let outer = match password {
        None => Outer {
            format: FORMAT.into(),
            sealed: false,
            content: Some(signed.content.clone()),
            signature: Some(signed.signature.clone()),
            salt: None,
            nonce: None,
            data: None,
        },
        Some(pw) => {
            if pw.chars().count() < MIN_PASSWORD {
                return Err(refused("A password needs at least 8 characters."));
            }
            let mut salt = [0u8; 16];
            let mut nonce = [0u8; 12];
            getrandom::fill(&mut salt).map_err(|_| refused("No secure random numbers are available."))?;
            getrandom::fill(&mut nonce).map_err(|_| refused("No secure random numbers are available."))?;
            let plain = Zeroizing::new(
                serde_json::to_vec(signed).map_err(|_| refused("The feedback could not be written."))?,
            );
            let ct = cipher(pw, &salt)?
                .encrypt(
                    Nonce::from_slice(&nonce),
                    Payload {
                        msg: &plain,
                        aad: FORMAT.as_bytes(),
                    },
                )
                .map_err(|_| refused("The feedback could not be sealed."))?;
            Outer {
                format: FORMAT.into(),
                sealed: true,
                content: None,
                signature: None,
                salt: Some(hex::encode(salt)),
                nonce: Some(hex::encode(nonce)),
                data: Some(base64::engine::general_purpose::STANDARD.encode(ct)),
            }
        }
    };
    serde_json::to_vec_pretty(&outer).map_err(|_| refused("The feedback could not be written."))
}

/// Whether the bytes are a sealed feedback file (without opening it).
pub fn is_sealed(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Outer>(bytes).is_ok_and(|o| o.sealed)
}

/// Read a feedback file's signed form (unsealing it with the password). The signature is not
/// checked here: [`verify`] does that, against what the content says.
pub fn read(bytes: &[u8], password: Option<&str>) -> Result<Signed, FileError> {
    if bytes.len() > MAX_FILE {
        return Err(refused(
            "This file is too large to be a Folio feedback file. Nothing was changed.",
        ));
    }
    let outer: Outer = serde_json::from_slice(bytes)
        .map_err(|_| refused("This is not a Folio feedback file, or it is damaged. Nothing was changed."))?;
    if outer.format != FORMAT {
        return Err(refused(
            "This feedback file was made by a version of Folio this one does not know. Nothing was changed.",
        ));
    }
    if !outer.sealed {
        return match (outer.content, outer.signature) {
            (Some(content), Some(signature)) => Ok(Signed { content, signature }),
            _ => Err(refused(
                "This feedback file is missing its content or its signature. Nothing was changed.",
            )),
        };
    }
    let Some(pw) = password.filter(|p| !p.is_empty()) else {
        return Err(FileError::NeedsPassword);
    };
    let damaged = || refused("This sealed feedback file is damaged. Nothing was changed.");
    let salt = outer.salt.and_then(|s| hex::decode(s).ok()).ok_or_else(damaged)?;
    let nonce = outer
        .nonce
        .and_then(|s| hex::decode(s).ok())
        .filter(|n| n.len() == 12)
        .ok_or_else(damaged)?;
    let data = outer
        .data
        .and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok())
        .ok_or_else(damaged)?;
    let plain = Zeroizing::new(
        cipher(pw, &salt)?
            .decrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &data,
                    aad: FORMAT.as_bytes(),
                },
            )
            .map_err(|_| FileError::WrongPassword)?,
    );
    serde_json::from_slice(&plain).map_err(|_| damaged())
}

/// The content of a signed form, once its signature checks out with the key the content names.
pub fn verify(signed: &Signed) -> Result<Content, FileError> {
    let content: Content = serde_json::from_str(&signed.content)
        .map_err(|_| refused("This feedback file's content could not be read. Nothing was changed."))?;
    if content.format != FORMAT {
        return Err(refused(
            "This feedback file was made by a version of Folio this one does not know. Nothing was changed.",
        ));
    }
    if !crate::people::signature_valid(
        &content.instructor.public_key,
        &message(&signed.content),
        &signed.signature,
    ) {
        return Err(refused(
            "The instructor's signature does not match this file: it was changed after it was signed, or it is damaged. Nothing was changed.",
        ));
    }
    Ok(content)
}

/// SHA-256 of a file's bytes (identifies one file; a second import of the same file is refused).
pub fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
