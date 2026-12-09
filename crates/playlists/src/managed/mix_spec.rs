//! Typed configuration for LLM-curated and rule-driven custom mixes.
//! Stored inside `managed_playlists.source_spec` and exposed via OpenAPI so
//! both the future Web UI and automated planners share one schema.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const MAX_MIX_PROMPT_CHARS: usize = 1000;
pub const MAX_MIX_ERA_CHARS: usize = 64;
pub const MAX_MIX_LIST_ITEMS: usize = 12;
pub const MIN_MIX_TRACKS: u16 = 5;
pub const MAX_MIX_TRACKS: u16 = 200;
pub const DEFAULT_MIX_TRACKS: u16 = 50;
pub const DEFAULT_MIX_MIN_TRACKS: u16 = 5;

fn default_max_tracks() -> u16 {
    DEFAULT_MIX_TRACKS
}

fn default_min_tracks() -> u16 {
    DEFAULT_MIX_MIN_TRACKS
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seed_artists: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vibe_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub era: Option<String>,
    #[serde(default = "default_max_tracks")]
    pub max_tracks: u16,
    #[serde(default = "default_min_tracks")]
    pub min_tracks: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub familiar_ratio_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub familiar_ratio_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub obscurity_level: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MixSpecError {
    #[error("mix spec is malformed: {0}")]
    Shape(String),
    #[error("at least one of `prompt`, `seed_artists`, or `vibe_tags` is required")]
    MissingCriteria,
    #[error("mix spec `{field}` is invalid")]
    Invalid { field: &'static str },
}

impl MixSpec {
    pub fn parse(value: &serde_json::Value) -> Result<Self, MixSpecError> {
        let parsed: Self = serde_json::from_value(value.clone())
            .map_err(|e| MixSpecError::Shape(e.to_string()))?;
        parsed.validate()
    }

    pub fn validate(mut self) -> Result<Self, MixSpecError> {
        self.prompt = clean_opt(self.prompt);
        if self
            .prompt
            .as_ref()
            .is_some_and(|p| p.chars().count() > MAX_MIX_PROMPT_CHARS)
        {
            return Err(MixSpecError::Invalid { field: "prompt" });
        }

        self.seed_artists =
            normalize_list(self.seed_artists, false).ok_or(MixSpecError::Invalid {
                field: "seed_artists",
            })?;
        self.vibe_tags = normalize_list(self.vibe_tags, true)
            .ok_or(MixSpecError::Invalid { field: "vibe_tags" })?;

        self.era = clean_opt(self.era);
        if self
            .era
            .as_ref()
            .is_some_and(|e| e.chars().count() > MAX_MIX_ERA_CHARS)
        {
            return Err(MixSpecError::Invalid { field: "era" });
        }

        if self.prompt.is_none() && self.seed_artists.is_empty() && self.vibe_tags.is_empty() {
            return Err(MixSpecError::MissingCriteria);
        }

        if !(MIN_MIX_TRACKS..=MAX_MIX_TRACKS).contains(&self.max_tracks) {
            return Err(MixSpecError::Invalid {
                field: "max_tracks",
            });
        }
        if self.min_tracks == 0 || self.min_tracks > self.max_tracks {
            return Err(MixSpecError::Invalid {
                field: "min_tracks",
            });
        }

        validate_unit_float(self.familiar_ratio_min, "familiar_ratio_min")?;
        validate_unit_float(self.familiar_ratio_max, "familiar_ratio_max")?;
        if let (Some(min), Some(max)) = (self.familiar_ratio_min, self.familiar_ratio_max)
            && min > max
        {
            return Err(MixSpecError::Invalid {
                field: "familiar_ratio_max",
            });
        }
        validate_unit_float(self.obscurity_level, "obscurity_level")?;

        Ok(self)
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).expect("mix spec serializes")
    }
}

fn clean_opt(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn normalize_list(items: Vec<String>, lowercase: bool) -> Option<Vec<String>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let formatted = if lowercase {
            trimmed.to_lowercase()
        } else {
            trimmed.to_owned()
        };
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            out.push(formatted);
        }
    }
    if out.len() > MAX_MIX_LIST_ITEMS {
        return None;
    }
    Some(out)
}

fn validate_unit_float(val: Option<f64>, field: &'static str) -> Result<(), MixSpecError> {
    if let Some(v) = val
        && (!v.is_finite() || !(0.0..=1.0).contains(&v))
    {
        return Err(MixSpecError::Invalid { field });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_legacy_prompt_spec_and_structured_mix_spec() {
        let legacy = MixSpec::parse(&json!({
            "prompt": "  Dreamy shoegaze for late nights  ",
            "max_tracks": 50,
            "min_tracks": 5
        }))
        .unwrap();
        assert_eq!(
            legacy.prompt.as_deref(),
            Some("Dreamy shoegaze for late nights")
        );
        assert_eq!(legacy.max_tracks, 50);
        assert_eq!(legacy.min_tracks, 5);
        assert!(legacy.seed_artists.is_empty());

        let structured = MixSpec::parse(&json!({
            "seed_artists": ["Radiohead", "  radiohead ", "Jeff Buckley"],
            "vibe_tags": [" Indie Rock ", "art-rock", "INDIE ROCK"],
            "era": " 90s-2000s ",
            "obscurity_level": 0.7,
            "familiar_ratio_min": 0.2,
            "familiar_ratio_max": 0.4
        }))
        .unwrap();
        assert_eq!(structured.seed_artists, vec!["Radiohead", "Jeff Buckley"]);
        assert_eq!(structured.vibe_tags, vec!["indie rock", "art-rock"]);
        assert_eq!(structured.era.as_deref(), Some("90s-2000s"));
        assert_eq!(structured.obscurity_level, Some(0.7));
        assert_eq!(structured.max_tracks, DEFAULT_MIX_TRACKS);
    }

    #[test]
    fn rejects_empty_criteria_and_out_of_bounds_values() {
        assert_eq!(
            MixSpec::parse(&json!({ "max_tracks": 50 })),
            Err(MixSpecError::MissingCriteria)
        );
        assert!(matches!(
            MixSpec::parse(&json!({ "prompt": "x", "max_tracks": 3 })),
            Err(MixSpecError::Invalid {
                field: "max_tracks"
            })
        ));
        assert!(matches!(
            MixSpec::parse(
                &json!({ "prompt": "x", "familiar_ratio_min": 0.8, "familiar_ratio_max": 0.3 })
            ),
            Err(MixSpecError::Invalid {
                field: "familiar_ratio_max"
            })
        ));
        assert!(matches!(
            MixSpec::parse(&json!({ "prompt": "x", "obscurity_level": 1.2 })),
            Err(MixSpecError::Invalid {
                field: "obscurity_level"
            })
        ));
    }
}
