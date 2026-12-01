//! Settings contracts (T1.12). The `settings` domain module is the only writer.
//! Agents and capabilities never change settings: these commands are granted to the user only.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Revision;

/// Colour theme. `System` follows the OS light/dark setting; `Light` is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ThemePreference {
    System,
    Dark,
    /// The default: Folio's warm cream theme (Folio brief, "Default theme"), until you choose
    /// otherwise.
    #[default]
    Light,
}

/// Motion level. `System` follows the Windows "Animation effects" setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MotionPreference {
    #[default]
    System,
    Full,
    Reduced,
    Off,
}

/// The saved appearance settings. Revision 0 means "never saved; these are the defaults".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AppearanceSettings {
    pub theme: ThemePreference,
    pub motion: MotionPreference,
    pub revision: Revision,
}

/// Payload of `settings.appearance.set`. Unknown fields are rejected.
/// The command envelope's target must be `{ record_id: "appearance", expected_revision }`: it guards against overwriting a newer
/// save (for example one made in a second window).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SetAppearance {
    pub theme: ThemePreference,
    pub motion: MotionPreference,
}
