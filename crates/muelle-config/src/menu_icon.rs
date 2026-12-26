//! The icon before the app's name on the menu bar.

use serde::{Deserialize, Serialize};

/// What the icon before the app's name looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuBarIcon {
    #[default]
    /// Muelle's wave. Saved settings that chose the Windows squares, which
    /// this replaced, read as it.
    #[serde(alias = "windows")]
    Wave,
    /// The macOS silhouette.
    Macos,
    /// The user's own picture (`Config::menu_bar_icon_file`); the ring while
    /// there is none that can be read.
    Custom,
    /// A hollow ring. Also what a look added by a newer version reads as
    /// (serde needs this fallback last).
    #[serde(other)]
    Ring,
}
