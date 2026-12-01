//! Model runtime contracts (M4). Every figure here is measured on this machine, never claimed.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::TimestampMs;

/// What this machine has, as measured by the hardware probe. `None` means "could not be
/// measured here", never "zero".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HardwareProfile {
    pub os: Option<String>,
    pub cpu_brand: Option<String>,
    pub physical_cores: Option<u32>,
    pub logical_cores: u32,
    pub avx2: bool,
    pub avx512f: bool,
    #[ts(type = "number")]
    pub ram_total_bytes: u64,
    #[ts(type = "number")]
    pub ram_available_bytes: u64,
    /// Free space on the drive that holds Folio's data.
    #[ts(type = "number | null")]
    pub disk_free_bytes: Option<u64>,
    /// Graphics adapters as named by the operating system (integrated or discrete).
    pub graphics: Option<Vec<String>>,
    #[ts(type = "number")]
    pub probed_at: TimestampMs,
}

/// A registered model file (owner: `models`). The file stays where the user keeps it; Folio
/// records what its header says and its size and modification time, so a changed or moved file
/// is noticed before it is loaded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelSummary {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::ModelProfile>,
    /// The name in the file, or the file name.
    pub name: String,
    pub file_name: String,
    pub path: String,
    /// Who made it, when the file says.
    pub organization: Option<String>,
    /// The maker's size label (e.g. "14B"), when the file says.
    pub size_label: Option<String>,
    #[ts(type = "number")]
    pub file_size: u64,
    pub architecture: String,
    /// Quantisation, e.g. "Q4_K_M", when the file says.
    pub quantization: Option<String>,
    #[ts(type = "number")]
    pub parameters: u64,
    /// The longest context the model was trained for, when the file says.
    #[ts(type = "number | null")]
    pub trained_context: Option<u64>,
    pub has_chat_template: bool,
    pub revision: crate::Revision,
    #[ts(type = "number")]
    pub registered_at: TimestampMs,
    /// Whether the file is still where it was, unchanged (checked when listed).
    pub file_state: ModelFileState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum ModelFileState {
    Present,
    Missing,
    /// Size or modification time differs from registration: register it again to use it.
    Changed,
}

/// Host-only payload for `model.register`: the host read the header from a path the user chose
/// in the native file dialog. Never accepted from the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterModel {
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub organization: Option<String>,
    #[serde(default)]
    pub size_label: Option<String>,
    pub file_size: u64,
    pub file_mtime_ms: i64,
    pub architecture: String,
    pub quantization: Option<String>,
    pub parameters: u64,
    pub trained_context: Option<u64>,
    pub layers: u64,
    pub embedding: u64,
    pub heads: u64,
    pub heads_kv: u64,
    pub key_length: u64,
    pub value_length: u64,
    pub has_chat_template: bool,
}

/// Memory a model needs at a context size: an estimate, with its parts shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemoryEstimate {
    #[ts(type = "number")]
    pub context: u64,
    #[ts(type = "number")]
    pub weights_bytes: u64,
    #[ts(type = "number")]
    pub kv_cache_bytes: u64,
    #[ts(type = "number")]
    pub overhead_bytes: u64,
    #[ts(type = "number")]
    pub total_bytes: u64,
}

/// The admission check for loading a model: the estimate against memory free right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Admission {
    pub estimate: MemoryEstimate,
    #[ts(type = "number")]
    pub available_bytes: u64,
    /// Memory left for Windows and other programs, which the model may not use.
    #[ts(type = "number")]
    pub reserve_bytes: u64,
    pub fits: bool,
}

/// A model in the list, with its admission check at the default context.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelListing {
    pub model: ModelSummary,
    pub appearance: ModelAppearance,
    pub admission: Admission,
    /// The latest benchmark of this model's current revision, if any.
    pub benchmark: Option<BenchmarkResult>,
}

/// The local inference server, as observed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RuntimeStatus {
    /// Whether this build of Folio includes the server, and its source.
    pub installed: Option<RuntimeBuild>,
    pub state: RuntimeState,
    /// Why it is refused or gave up, in words.
    pub detail: Option<String>,
    #[ts(type = "string | null")]
    pub model_id: Option<crate::Id<crate::kinds::ModelProfile>>,
    #[ts(type = "number | null")]
    pub context: Option<u64>,
    /// How many times the server has been started for this model (restarts show here).
    pub launches: u32,
    /// While loading: how much of the model the server reports loaded (0 to 1). None when the
    /// server has not reported yet, or is not loading.
    pub load_fraction: Option<f32>,
    /// Once loaded: where the model lives (GPU or main memory), from the server's own report.
    pub placement: Option<ModelPlacement>,
}

/// Where a loaded model's weights are, as the model server reported when loading it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelPlacement {
    /// The GPUs used, as the driver names them (empty: main memory only).
    pub gpus: Vec<String>,
    /// Layers on the GPU, and all layers (None when the server did not say).
    pub gpu_layers: Option<u32>,
    pub total_layers: Option<u32>,
    /// Weights in GPU memory and in main memory, MiB.
    #[ts(type = "number")]
    pub gpu_mib: u64,
    #[ts(type = "number")]
    pub cpu_mib: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RuntimeBuild {
    pub llama_commit: String,
    pub source: String,
    pub files: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeState {
    NotInstalled,
    Idle,
    Loading,
    Ready,
    Restarting,
    GaveUp,
    Refused,
}

/// `runtime.load`: start the server with a registered model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LoadModel {
    #[ts(type = "string")]
    pub model_id: crate::Id<crate::kinds::ModelProfile>,
    #[ts(type = "number")]
    pub context: u64,
}

/// One benchmark of a model on this machine (owner: `models`), measured by the benchmark task:
/// the server's own timings over several identical runs, median taken.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BenchmarkResult {
    #[ts(type = "string")]
    pub model_id: crate::Id<crate::kinds::ModelProfile>,
    pub model_revision: crate::Revision,
    #[ts(type = "number")]
    pub context: u64,
    pub threads: u32,
    pub llama_commit: String,
    pub runs: u32,
    #[ts(type = "number")]
    pub prompt_tokens: u64,
    /// Reading the prompt, tokens per second (median).
    pub prompt_tokens_per_second: f64,
    #[ts(type = "number")]
    pub generated_tokens: u64,
    /// Writing the answer, tokens per second (median).
    pub generation_tokens_per_second: f64,
    /// Highest memory the server used while measured, when it could be read.
    #[ts(type = "number | null")]
    pub peak_memory_bytes: Option<u64>,
    #[ts(type = "number")]
    pub measured_at: TimestampMs,
}

/// How the user wants a model shown (owner: `models`). Separate from the model record, so
/// restyling a cartridge never changes the model's revision (which approvals and benchmarks bind).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelAppearance {
    /// A name to show instead of the file's (None: the file's).
    pub display_name: Option<String>,
    /// The user's description ("Great for coding").
    pub note: String,
    pub tags: Vec<String>,
    /// Cartridge colour, "#rrggbb".
    pub color: String,
    /// The colour first given (restored by "Reset to defaults").
    pub default_color: String,
    pub favorite: bool,
    /// SHA-256 of the label picture, if the user added one (`model.label_image` returns it).
    pub image_sha256: Option<String>,
    pub revision: crate::Revision,
    /// A short name shown on the cartridge instead of the model name (None: the model name).
    pub nickname: Option<String>,
}

/// `model.appearance.set`: everything editable at once (the edit window saves together).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SetModelAppearance {
    pub display_name: Option<String>,
    /// The cartridge's name (None: the model name).
    #[serde(default)]
    pub nickname: Option<String>,
    pub note: String,
    pub tags: Vec<String>,
    pub color: String,
    pub favorite: bool,
    /// Drop the label picture.
    pub remove_image: bool,
}
