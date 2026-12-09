//! Per-user curation defaults & sliders persisted in `user_curation_preferences`.

use chrono::{DateTime, Utc};
use thiserror::Error;

pub const MIN_DEFAULT_PLAYLIST_SIZE: u16 = 15;
pub const MAX_DEFAULT_PLAYLIST_SIZE: u16 = 100;
pub const MAX_ROTATING_MIX_SLOTS: u8 = 8;
pub const MAX_TASTE_NOTES_CHARS: usize = 1000;

#[derive(Debug, Clone, PartialEq)]
pub struct UserCurationPreferences {
    pub region: String,
    pub default_playlist_size: u16,
    pub discovery_ratio: f64,
    pub obscurity_level: f64,
    pub rotating_mix_slots: u8,
    pub taste_notes: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl Default for UserCurationPreferences {
    fn default() -> Self {
        Self {
            region: "US".to_owned(),
            default_playlist_size: 50,
            discovery_ratio: 0.60,
            obscurity_level: 0.50,
            rotating_mix_slots: 4,
            taste_notes: None,
            updated_at: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpdateCurationPreferences {
    pub region: String,
    pub default_playlist_size: u16,
    pub discovery_ratio: f64,
    pub obscurity_level: f64,
    pub rotating_mix_slots: u8,
    pub taste_notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("invalid curation preference `{field}`")]
pub struct CurationPreferenceError {
    pub field: &'static str,
}

impl UpdateCurationPreferences {
    pub fn validate(mut self) -> Result<Self, CurationPreferenceError> {
        let code = self.region.trim().to_ascii_uppercase();
        if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(CurationPreferenceError { field: "region" });
        }
        self.region = code;

        if !(MIN_DEFAULT_PLAYLIST_SIZE..=MAX_DEFAULT_PLAYLIST_SIZE)
            .contains(&self.default_playlist_size)
        {
            return Err(CurationPreferenceError {
                field: "default_playlist_size",
            });
        }

        if !self.discovery_ratio.is_finite() || !(0.0..=1.0).contains(&self.discovery_ratio) {
            return Err(CurationPreferenceError {
                field: "discovery_ratio",
            });
        }

        if !self.obscurity_level.is_finite() || !(0.0..=1.0).contains(&self.obscurity_level) {
            return Err(CurationPreferenceError {
                field: "obscurity_level",
            });
        }

        if self.rotating_mix_slots > MAX_ROTATING_MIX_SLOTS {
            return Err(CurationPreferenceError {
                field: "rotating_mix_slots",
            });
        }

        self.taste_notes = self
            .taste_notes
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        if self
            .taste_notes
            .as_ref()
            .is_some_and(|n| n.chars().count() > MAX_TASTE_NOTES_CHARS)
        {
            return Err(CurationPreferenceError {
                field: "taste_notes",
            });
        }

        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_valid_preferences_and_rejects_invalid_fields() {
        let valid = UpdateCurationPreferences {
            region: " nz ".to_owned(),
            default_playlist_size: 50,
            discovery_ratio: 0.7,
            obscurity_level: 0.8,
            rotating_mix_slots: 4,
            taste_notes: Some("  short artist summaries only  ".to_owned()),
        }
        .validate()
        .unwrap();
        assert_eq!(valid.region, "NZ");
        assert_eq!(
            valid.taste_notes.as_deref(),
            Some("short artist summaries only")
        );

        assert!(matches!(
            UpdateCurationPreferences {
                region: "NZL".to_owned(),
                default_playlist_size: 50,
                discovery_ratio: 0.5,
                obscurity_level: 0.5,
                rotating_mix_slots: 4,
                taste_notes: None,
            }
            .validate(),
            Err(CurationPreferenceError { field: "region" })
        ));

        assert!(matches!(
            UpdateCurationPreferences {
                region: "US".to_owned(),
                default_playlist_size: 10,
                discovery_ratio: 0.5,
                obscurity_level: 0.5,
                rotating_mix_slots: 4,
                taste_notes: None,
            }
            .validate(),
            Err(CurationPreferenceError {
                field: "default_playlist_size"
            })
        ));
    }
}
