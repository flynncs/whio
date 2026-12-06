//! Where an editorial playlist reads its tracks from: the managed
//! playlist's `source_spec`, parsed. Pure: no I/O.

use serde::{Deserialize, Serialize};

use super::editorial::{ChartCountry, MAX_PLAYLIST_TRACKS, PlaylistSearchScope};

/// The tracks a refresh keeps when the spec names no count.
pub const DEFAULT_MAX_TRACKS: u16 = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "origin", rename_all = "snake_case", deny_unknown_fields)]
pub enum EditorialOrigin {
    /// The first of a country's chart playlists, such as its top songs.
    Chart { country: String },
    /// One of a country's genre chart playlists, by title.
    ChartGenre { country: String, genre: String },
    /// The first playlist of a mood or genre category, by title.
    Mood { category: String },
    /// The top result of a playlist search. A search outlives the provider
    /// renaming or replacing the playlist it finds.
    Search {
        query: String,
        #[serde(default)]
        scope: SearchScope,
    },
    /// One provider playlist, by its id.
    Playlist { playlist_id: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchScope {
    #[default]
    Featured,
    Community,
}

impl From<SearchScope> for PlaylistSearchScope {
    fn from(scope: SearchScope) -> Self {
        match scope {
            SearchScope::Featured => Self::Featured,
            SearchScope::Community => Self::Community,
        }
    }
}

/// An origin plus how many tracks to keep: `{"origin": ..., "max_tracks": n}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorialSourceSpec {
    pub origin: EditorialOrigin,
    pub max_tracks: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceSpecError {
    #[error("source spec is not an editorial source: {0}")]
    Shape(String),
    #[error("source spec {field} is invalid")]
    Invalid { field: &'static str },
}

impl EditorialSourceSpec {
    pub fn parse(value: &serde_json::Value) -> Result<Self, SourceSpecError> {
        let mut fields = value
            .as_object()
            .cloned()
            .ok_or_else(|| SourceSpecError::Shape("expected an object".to_owned()))?;
        let max_tracks = match fields.remove("max_tracks") {
            None => DEFAULT_MAX_TRACKS,
            Some(raw) => raw
                .as_u64()
                .and_then(|count| u16::try_from(count).ok())
                .ok_or(SourceSpecError::Invalid {
                    field: "max_tracks",
                })?,
        };
        let origin = serde_json::from_value(serde_json::Value::Object(fields))
            .map_err(|error| SourceSpecError::Shape(error.to_string()))?;
        let spec = Self { origin, max_tracks };
        spec.validate()?;
        Ok(spec)
    }

    pub fn to_json(&self) -> serde_json::Value {
        let mut value = serde_json::to_value(&self.origin).expect("an editorial origin serializes");
        value["max_tracks"] = self.max_tracks.into();
        value
    }

    /// The country of a chart origin, validated.
    pub fn chart_country(&self) -> Option<ChartCountry> {
        match &self.origin {
            EditorialOrigin::Chart { country } | EditorialOrigin::ChartGenre { country, .. } => {
                ChartCountry::new(country).ok()
            }
            _ => None,
        }
    }

    fn validate(&self) -> Result<(), SourceSpecError> {
        if !(1..=MAX_PLAYLIST_TRACKS).contains(&self.max_tracks) {
            return Err(SourceSpecError::Invalid {
                field: "max_tracks",
            });
        }
        let text = |value: &str, field| {
            let value = value.trim();
            if value.is_empty() || value.chars().count() > 500 {
                Err(SourceSpecError::Invalid { field })
            } else {
                Ok(())
            }
        };
        match &self.origin {
            EditorialOrigin::Chart { country } => {
                ChartCountry::new(country)
                    .map_err(|_| SourceSpecError::Invalid { field: "country" })?;
            }
            EditorialOrigin::ChartGenre { country, genre } => {
                ChartCountry::new(country)
                    .map_err(|_| SourceSpecError::Invalid { field: "country" })?;
                text(genre, "genre")?;
            }
            EditorialOrigin::Mood { category } => text(category, "category")?,
            EditorialOrigin::Search { query, .. } => text(query, "query")?,
            EditorialOrigin::Playlist { playlist_id } => text(playlist_id, "playlist_id")?,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn specs_parse_each_origin_with_a_default_track_count() {
        let chart =
            EditorialSourceSpec::parse(&json!({"origin": "chart", "country": "zz"})).unwrap();
        assert_eq!(chart.max_tracks, DEFAULT_MAX_TRACKS);
        assert_eq!(chart.chart_country().unwrap().as_str(), "ZZ");

        let search = EditorialSourceSpec::parse(
            &json!({"origin": "search", "query": "Gym Music", "max_tracks": 40}),
        )
        .unwrap();
        assert_eq!(
            search.origin,
            EditorialOrigin::Search {
                query: "Gym Music".to_owned(),
                scope: SearchScope::Featured
            }
        );
        assert_eq!(search.max_tracks, 40);

        for value in [
            json!({"origin": "chart_genre", "country": "US", "genre": "Hip Hop"}),
            json!({"origin": "mood", "category": "Workout"}),
            json!({"origin": "search", "query": "rap", "scope": "community"}),
            json!({"origin": "playlist", "playlist_id": "RDCLAK5uy_x"}),
        ] {
            let spec = EditorialSourceSpec::parse(&value).unwrap();
            assert_eq!(EditorialSourceSpec::parse(&spec.to_json()).unwrap(), spec);
        }
    }

    #[test]
    fn malformed_specs_are_refused() {
        for value in [
            json!({}),
            json!({"origin": "radio", "seed": "x"}),
            json!({"origin": "chart", "country": "Global"}),
            json!({"origin": "chart", "country": "ZZ", "extra": true}),
            json!({"origin": "search", "query": "  "}),
            json!({"origin": "playlist", "playlist_id": "x", "max_tracks": 0}),
            json!({"origin": "playlist", "playlist_id": "x", "max_tracks": 501}),
        ] {
            assert!(EditorialSourceSpec::parse(&value).is_err(), "{value}");
        }
    }
}
