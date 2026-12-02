//! Reading a GGUF model file's header (T4.3): what it is and what it needs, without loading it.
//!
//! The file is untrusted. Every length and count is checked against the file's size before
//! anything is allocated, strings are capped, and the whole read is bounded, so a damaged or
//! hostile header is refused with a reason rather than exhausting memory or panicking.

use std::collections::BTreeMap;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use serde::Serialize;

const MAGIC: &[u8; 4] = b"GGUF";
/// Longest metadata string kept (chat templates can be long; token strings are skipped).
const MAX_KEPT_STRING: u64 = 256 * 1024;
const MAX_KEY: u64 = 64 * 1024;
const MAX_DIMS: u32 = 8;
/// Upper bound on header size we are willing to read (tokenizer arrays can be tens of MB).
const MAX_HEADER_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GgufInfo {
    pub version: u32,
    pub architecture: String,
    pub name: Option<String>,
    /// Who made it, when the file says (`general.organization`, else `general.author`).
    pub organization: Option<String>,
    /// The size as the maker labels it (e.g. "14B"), when the file says.
    pub size_label: Option<String>,
    /// Quantisation as llama.cpp names it (e.g. "Q4_K_M"), when the file says.
    pub file_type: Option<String>,
    pub trained_context: Option<u64>,
    pub layers: u64,
    pub embedding: u64,
    pub heads: u64,
    pub heads_kv: u64,
    pub key_length: u64,
    pub value_length: u64,
    pub vocab_size: Option<u64>,
    /// Total weights, counted from the tensor shapes.
    pub parameters: u64,
    pub tensor_count: u64,
    pub file_size: u64,
    pub has_chat_template: bool,
    /// The chat template's family, recognised from its markers (see [`template_family`]); `None`
    /// when there is no template or it is not one Folio recognises.
    pub chat_template_family: Option<String>,
}

/// Recognise a chat template's family from the markers it writes. Only for explaining it to the
/// student; the runtime applies the template as written either way.
pub fn template_family(t: &str) -> Option<&'static str> {
    let has = |m: &str| t.contains(m);
    Some(if has("<|im_start|>") {
        "ChatML (Qwen, SmolLM and others)"
    } else if has("<|start_header_id|>") {
        "Llama 3"
    } else if has("<start_of_turn>") {
        "Gemma"
    } else if has("[INST]") {
        "Mistral / Llama 2"
    } else if has("<|user|>") || has("<|assistant|>") {
        "Phi / Zephyr"
    } else if has("<｜User｜>") || has("<｜Assistant｜>") {
        "DeepSeek"
    } else {
        return None;
    })
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GgufError {
    #[error("this is not a GGUF model file")]
    NotGguf,
    #[error("GGUF version {0} is not supported")]
    Version(u32),
    #[error("the model file is damaged ({0})")]
    Damaged(String),
    #[error("the model file does not say {0}")]
    Missing(&'static str),
    #[error("could not read the model file: {0}")]
    Io(String),
}

#[derive(Debug, Clone)]
#[allow(dead_code)] // every GGUF value type is decoded; not every one is read yet
enum Val {
    U(u64),
    I(i64),
    F(f64),
    Bool(bool),
    Str(String),
    /// Arrays are not kept, only their length.
    Array(u64),
    /// A string too long to keep.
    Skipped,
}

struct R<T: Read> {
    inner: T,
    pos: u64,
    size: u64,
}

impl<T: Read> R<T> {
    fn bytes(&mut self, n: u64) -> Result<Vec<u8>, GgufError> {
        if n > self.size.saturating_sub(self.pos) {
            return Err(GgufError::Damaged(
                "a length runs past the end of the file".into(),
            ));
        }
        let mut b = vec![0u8; usize::try_from(n).map_err(|_| GgufError::Damaged("length".into()))?];
        self.inner
            .read_exact(&mut b)
            .map_err(|e| GgufError::Io(e.to_string()))?;
        self.pos += n;
        if self.pos > MAX_HEADER_BYTES {
            return Err(GgufError::Damaged("the header is implausibly large".into()));
        }
        Ok(b)
    }
    fn skip(&mut self, n: u64) -> Result<(), GgufError> {
        if n > self.size.saturating_sub(self.pos) {
            return Err(GgufError::Damaged(
                "a length runs past the end of the file".into(),
            ));
        }
        std::io::copy(&mut (&mut self.inner).take(n), &mut std::io::sink())
            .map_err(|e| GgufError::Io(e.to_string()))?;
        self.pos += n;
        if self.pos > MAX_HEADER_BYTES {
            return Err(GgufError::Damaged("the header is implausibly large".into()));
        }
        Ok(())
    }
    fn u32(&mut self) -> Result<u32, GgufError> {
        let b = self.bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&mut self) -> Result<u64, GgufError> {
        let b = self.bytes(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(&b);
        Ok(u64::from_le_bytes(a))
    }
    fn string(&mut self, keep_up_to: u64) -> Result<Option<String>, GgufError> {
        let n = self.u64()?;
        if n > keep_up_to {
            self.skip(n)?;
            return Ok(None);
        }
        let b = self.bytes(n)?;
        Ok(Some(String::from_utf8_lossy(&b).into_owned()))
    }
    fn value(&mut self, ty: u32, depth: u8) -> Result<Val, GgufError> {
        Ok(match ty {
            0 => Val::U(u64::from(self.bytes(1)?[0])),
            1 => Val::I(i64::from(self.bytes(1)?[0] as i8)),
            2 => {
                let b = self.bytes(2)?;
                Val::U(u64::from(u16::from_le_bytes([b[0], b[1]])))
            }
            3 => {
                let b = self.bytes(2)?;
                Val::I(i64::from(i16::from_le_bytes([b[0], b[1]])))
            }
            4 => Val::U(u64::from(self.u32()?)),
            5 => Val::I(i64::from(self.u32()? as i32)),
            6 => Val::F(f64::from(f32::from_bits(self.u32()?))),
            7 => Val::Bool(self.bytes(1)?[0] != 0),
            8 => self.string(MAX_KEPT_STRING)?.map_or(Val::Skipped, Val::Str),
            9 => {
                if depth > 0 {
                    return Err(GgufError::Damaged("nested arrays".into()));
                }
                let item = self.u32()?;
                let count = self.u64()?;
                if count > self.size {
                    return Err(GgufError::Damaged("an array is longer than the file".into()));
                }
                let width = match item {
                    0 | 1 | 7 => Some(1),
                    2 | 3 => Some(2),
                    4..=6 => Some(4),
                    10..=12 => Some(8),
                    _ => None,
                };
                match (item, width) {
                    (_, Some(w)) => self.skip(
                        count
                            .checked_mul(w)
                            .ok_or_else(|| GgufError::Damaged("array size".into()))?,
                    )?,
                    (8, None) => {
                        for _ in 0..count {
                            let n = self.u64()?;
                            self.skip(n)?;
                        }
                    }
                    _ => return Err(GgufError::Damaged(format!("unknown array item type {item}"))),
                }
                Val::Array(count)
            }
            10 => Val::U(self.u64()?),
            11 => Val::I(self.u64()? as i64),
            12 => Val::F(f64::from_bits(self.u64()?)),
            t => return Err(GgufError::Damaged(format!("unknown value type {t}"))),
        })
    }
}

/// llama.cpp's `general.file_type` numbers (llama_ftype), for display.
fn file_type_name(n: u64) -> Option<&'static str> {
    Some(match n {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        7 => "Q8_0",
        8 => "Q5_0",
        9 => "Q5_1",
        10 => "Q2_K",
        11 => "Q3_K_S",
        12 => "Q3_K_M",
        13 => "Q3_K_L",
        14 => "Q4_K_S",
        15 => "Q4_K_M",
        16 => "Q5_K_S",
        17 => "Q5_K_M",
        18 => "Q6_K",
        19 => "IQ2_XXS",
        20 => "IQ2_XS",
        21 => "Q2_K_S",
        22 => "IQ3_XS",
        23 => "IQ3_XXS",
        24 => "IQ1_S",
        25 => "IQ4_NL",
        26 => "IQ3_S",
        27 => "IQ3_M",
        28 => "IQ2_S",
        29 => "IQ2_M",
        30 => "IQ4_XS",
        31 => "IQ1_M",
        32 => "BF16",
        36 => "TQ1_0",
        37 => "TQ2_0",
        38 => "MXFP4",
        _ => return None,
    })
}

/// Read the header of the GGUF file at `path`.
pub fn read(path: &Path) -> Result<GgufInfo, GgufError> {
    let mut f = std::fs::File::open(path).map_err(|e| GgufError::Io(e.to_string()))?;
    let size = f
        .seek(SeekFrom::End(0))
        .map_err(|e| GgufError::Io(e.to_string()))?;
    f.seek(SeekFrom::Start(0))
        .map_err(|e| GgufError::Io(e.to_string()))?;
    parse(BufReader::with_capacity(1 << 16, f), size)
}

/// A vision projector (`mmproj`) file, as its header describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectorInfo {
    pub projector_type: Option<String>,
    pub file_size: u64,
    /// The width of what the projector hands the language model (`clip.vision.projection_dim`),
    /// when the file says: it must equal the model's embedding width.
    pub projection_dim: Option<u64>,
}

/// Read a vision projector's header: it must be a GGUF of architecture `clip` with a vision
/// encoder. Anything else is refused (a chat model, an audio-only projector, a damaged file).
pub fn read_projector(path: &Path) -> Result<ProjectorInfo, GgufError> {
    let mut f = std::fs::File::open(path).map_err(|e| GgufError::Io(e.to_string()))?;
    let size = f
        .seek(SeekFrom::End(0))
        .map_err(|e| GgufError::Io(e.to_string()))?;
    f.seek(SeekFrom::Start(0))
        .map_err(|e| GgufError::Io(e.to_string()))?;
    parse_projector(BufReader::with_capacity(1 << 16, f), size)
}

pub fn parse_projector(src: impl Read, size: u64) -> Result<ProjectorInfo, GgufError> {
    let mut r = R {
        inner: src,
        pos: 0,
        size,
    };
    if r.bytes(4).map_err(|_| GgufError::NotGguf)? != MAGIC {
        return Err(GgufError::NotGguf);
    }
    let version = r.u32()?;
    if !(2..=3).contains(&version) {
        return Err(GgufError::Version(version));
    }
    let tensor_count = r.u64()?;
    let kv_count = r.u64()?;
    if tensor_count > size / 24 || kv_count > size / 12 {
        return Err(GgufError::Damaged("counts larger than the file allows".into()));
    }
    let mut kv: BTreeMap<String, Val> = BTreeMap::new();
    for _ in 0..kv_count {
        let key = r
            .string(MAX_KEY)?
            .ok_or_else(|| GgufError::Damaged("a metadata key is too long".into()))?;
        let ty = r.u32()?;
        let v = r.value(ty, 0)?;
        kv.insert(key, v);
    }
    match kv.get("general.architecture") {
        Some(Val::Str(a)) if a == "clip" => {}
        Some(Val::Str(_)) => {
            return Err(GgufError::Damaged(
                "this is not a vision projector (mmproj) file".into(),
            ))
        }
        _ => return Err(GgufError::Missing("its architecture")),
    }
    if !matches!(kv.get("clip.has_vision_encoder"), Some(Val::Bool(true))) {
        return Err(GgufError::Damaged("this projector has no vision encoder".into()));
    }
    let projector_type = match kv
        .get("clip.projector_type")
        .or_else(|| kv.get("clip.vision.projector_type"))
    {
        Some(Val::Str(t)) => Some(t.chars().take(64).collect()),
        _ => None,
    };
    let projection_dim = match kv.get("clip.vision.projection_dim") {
        Some(Val::U(n)) => Some(*n),
        Some(Val::I(n)) if *n > 0 => Some(*n as u64),
        _ => None,
    };
    Ok(ProjectorInfo {
        projector_type,
        file_size: size,
        projection_dim,
    })
}

/// Parse a GGUF header from `src`, a stream of a file of `size` bytes.
pub fn parse(src: impl Read, size: u64) -> Result<GgufInfo, GgufError> {
    let mut r = R {
        inner: src,
        pos: 0,
        size,
    };
    if r.bytes(4).map_err(|_| GgufError::NotGguf)? != MAGIC {
        return Err(GgufError::NotGguf);
    }
    let version = r.u32()?;
    if !(2..=3).contains(&version) {
        return Err(GgufError::Version(version));
    }
    let tensor_count = r.u64()?;
    let kv_count = r.u64()?;
    if tensor_count > size / 24 || kv_count > size / 12 {
        return Err(GgufError::Damaged("counts larger than the file allows".into()));
    }
    let mut kv: BTreeMap<String, Val> = BTreeMap::new();
    for _ in 0..kv_count {
        let key = r
            .string(MAX_KEY)?
            .ok_or_else(|| GgufError::Damaged("a metadata key is too long".into()))?;
        let ty = r.u32()?;
        let v = r.value(ty, 0)?;
        kv.insert(key, v);
    }
    let mut parameters: u64 = 0;
    for _ in 0..tensor_count {
        r.string(MAX_KEY)?
            .ok_or_else(|| GgufError::Damaged("a tensor name is too long".into()))?;
        let dims = r.u32()?;
        if dims == 0 || dims > MAX_DIMS {
            return Err(GgufError::Damaged("a tensor has an impossible shape".into()));
        }
        let mut n: u64 = 1;
        for _ in 0..dims {
            n = n
                .checked_mul(r.u64()?)
                .ok_or_else(|| GgufError::Damaged("a tensor is impossibly large".into()))?;
        }
        let _ty = r.u32()?;
        let _offset = r.u64()?;
        parameters = parameters
            .checked_add(n)
            .ok_or_else(|| GgufError::Damaged("too many weights".into()))?;
    }

    let s = |k: &str| match kv.get(k) {
        Some(Val::Str(s)) => Some(s.clone()),
        _ => None,
    };
    let u = |k: &str| match kv.get(k) {
        Some(Val::U(n)) => Some(*n),
        Some(Val::I(n)) if *n >= 0 => Some(*n as u64),
        _ => None,
    };
    let arch = s("general.architecture").ok_or(GgufError::Missing("its architecture"))?;
    if arch.is_empty()
        || arch.len() > 64
        || !arch
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(GgufError::Damaged("an invalid architecture name".into()));
    }
    let a = |k: &str| u(&format!("{arch}.{k}"));
    let layers = a("block_count").ok_or(GgufError::Missing("its layer count"))?;
    let embedding = a("embedding_length").ok_or(GgufError::Missing("its embedding size"))?;
    let heads = a("attention.head_count").unwrap_or(0);
    let heads_kv = a("attention.head_count_kv").unwrap_or(heads);
    let head_dim = embedding.checked_div(heads).unwrap_or(0);
    let vocab_size = match kv.get("tokenizer.ggml.tokens") {
        Some(Val::Array(n)) => Some(*n),
        _ => a("vocab_size"),
    };
    Ok(GgufInfo {
        version,
        name: s("general.name"),
        organization: s("general.organization")
            .or_else(|| s("general.author"))
            .map(|x| x.chars().take(80).collect()),
        size_label: s("general.size_label").map(|x| x.chars().take(16).collect()),
        file_type: u("general.file_type")
            .and_then(file_type_name)
            .map(str::to_string),
        trained_context: a("context_length"),
        layers,
        embedding,
        heads,
        heads_kv,
        key_length: a("attention.key_length").unwrap_or(head_dim),
        value_length: a("attention.value_length").unwrap_or(head_dim),
        vocab_size,
        parameters,
        tensor_count,
        file_size: size,
        has_chat_template: matches!(
            kv.get("tokenizer.chat_template"),
            Some(Val::Str(_) | Val::Skipped)
        ),
        chat_template_family: match kv.get("tokenizer.chat_template") {
            Some(Val::Str(t)) => template_family(t).map(str::to_string),
            _ => None,
        },
        architecture: arch,
    })
}

/// Memory needed to run a model at a context size, as an estimate with its parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MemoryEstimate {
    pub context: u64,
    /// The weights (the file is memory-mapped, so its size is what it occupies).
    pub weights_bytes: u64,
    /// The attention cache: layers × context × (key + value width) × 2 bytes (f16).
    pub kv_cache_bytes: u64,
    /// Working buffers and the server itself: a fixed allowance plus a share of the weights.
    pub overhead_bytes: u64,
    pub total_bytes: u64,
}

pub const FIXED_OVERHEAD: u64 = 256 * 1024 * 1024;

/// Estimate memory at `context` tokens. An estimate: the benchmark (T4.5) records the real peak.
pub fn estimate(info: &GgufInfo, context: u64) -> MemoryEstimate {
    let kv_width = info
        .heads_kv
        .saturating_mul(info.key_length.saturating_add(info.value_length));
    let kv = info
        .layers
        .saturating_mul(context)
        .saturating_mul(kv_width)
        .saturating_mul(2);
    let overhead = FIXED_OVERHEAD.saturating_add(info.file_size / 20);
    MemoryEstimate {
        context,
        weights_bytes: info.file_size,
        kv_cache_bytes: kv,
        overhead_bytes: overhead,
        total_bytes: info.file_size.saturating_add(kv).saturating_add(overhead),
    }
}
