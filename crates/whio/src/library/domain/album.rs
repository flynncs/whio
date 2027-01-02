use chrono::Datelike;

use super::{
    AlbumId, Artist, ArtistCredit, ArtistId, ArtworkRef, FullTextSelector, IdSet, LibraryState,
    MatchQuality, RandomSeed, Range, RoleSet, SelectorText, SortDirection, SourceIdentity,
    SourceRepresentationFacts, Track, TrackView, ValidationError,
    text::{optional, required},
};
use crate::library::library::LibraryId;

const MAX_TITLE: usize = 500;
const MAX_TEXT: usize = 500;
const MAX_IDENTIFIER: usize = 64;
const MAX_COUNTRY: usize = 16;
const MIN_YEAR: i64 = 1_000;
const MAX_YEAR: i64 = 3_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Album {
    id: AlbumId,
    title: String,
    album_artist_id: Option<ArtistId>,
    year: Option<i32>,
    release_type: Option<String>,
    label: Option<String>,
    musicbrainz_release_group_id: Option<String>,
    musicbrainz_release_id: Option<String>,
}

impl Album {
    #[expect(clippy::too_many_arguments)]
    pub fn new(
        id: AlbumId,
        title: String,
        album_artist_id: Option<ArtistId>,
        year: Option<i32>,
        release_type: Option<String>,
        label: Option<String>,
        musicbrainz_release_group_id: Option<String>,
        musicbrainz_release_id: Option<String>,
    ) -> Result<Self, ValidationError> {
        Ok(Self {
            id,
            title: required("title", title, MAX_TITLE)?,
            album_artist_id,
            year: checked_year(year)?,
            release_type: canonical_release_type(release_type)?,
            label: optional("label", label, MAX_TEXT)?,
            musicbrainz_release_group_id: optional(
                "musicbrainz_release_group_id",
                musicbrainz_release_group_id,
                MAX_IDENTIFIER,
            )?,
            musicbrainz_release_id: optional(
                "musicbrainz_release_id",
                musicbrainz_release_id,
                MAX_IDENTIFIER,
            )?,
        })
    }
    pub fn id(&self) -> &AlbumId {
        &self.id
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn album_artist_id(&self) -> Option<&ArtistId> {
        self.album_artist_id.as_ref()
    }
    pub fn year(&self) -> Option<i32> {
        self.year
    }
    pub fn release_type(&self) -> Option<&str> {
        self.release_type.as_deref()
    }
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
    pub fn musicbrainz_release_group_id(&self) -> Option<&str> {
        self.musicbrainz_release_group_id.as_deref()
    }
    pub fn musicbrainz_release_id(&self) -> Option<&str> {
        self.musicbrainz_release_id.as_deref()
    }
}

define_str_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum DatePrecision {
        Year => "year",
        Month => "month",
        Day => "day",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PartialDate {
    date: chrono::NaiveDate,
    precision: DatePrecision,
}

impl PartialDate {
    pub fn new(date: chrono::NaiveDate, precision: DatePrecision) -> Self {
        Self { date, precision }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let trimmed = value.trim();
        let trimmed = trimmed.split(['T', ' ']).next().unwrap_or(trimmed);
        let parts: Vec<&str> = trimmed.split('-').collect();
        let (year, month, day, precision) = match parts.as_slice() {
            [y] => (component(y, 4)? as i32, 1, 1, DatePrecision::Year),
            [y, m] => (
                component(y, 4)? as i32,
                component(m, 2)?,
                1,
                DatePrecision::Month,
            ),
            [y, m, d] => (
                component(y, 4)? as i32,
                component(m, 2)?,
                component(d, 2)?,
                DatePrecision::Day,
            ),
            _ => return None,
        };
        if !(MIN_YEAR..=MAX_YEAR).contains(&i64::from(year)) {
            return None;
        }
        Some(Self {
            date: chrono::NaiveDate::from_ymd_opt(year, month, day)?,
            precision,
        })
    }

    pub fn as_str(&self) -> String {
        match self.precision {
            DatePrecision::Year => format!("{:04}", self.date.year()),
            DatePrecision::Month => format!("{:04}-{:02}", self.date.year(), self.date.month()),
            DatePrecision::Day => format!(
                "{:04}-{:02}-{:02}",
                self.date.year(),
                self.date.month(),
                self.date.day()
            ),
        }
    }
    pub fn date(&self) -> chrono::NaiveDate {
        self.date
    }
    pub fn precision(&self) -> DatePrecision {
        self.precision
    }
    pub fn year(&self) -> i32 {
        self.date.year()
    }
}

fn component(value: &str, max_digits: usize) -> Option<u32> {
    if value.is_empty() || value.len() > max_digits || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AlbumMetadata {
    title: String,
    album_artist: Option<ArtistCredit>,
    year: Option<i32>,
    release_type: Option<String>,
    label: Option<String>,
    musicbrainz_release_group_id: Option<String>,
    musicbrainz_release_id: Option<String>,
    release_date: Option<PartialDate>,
    release_country: Option<String>,
    compilation: Option<bool>,
    provider: Option<SourceIdentity>,
    artwork: Option<ArtworkRef>,
}

impl AlbumMetadata {
    pub fn new(title: String) -> Result<Self, ValidationError> {
        Ok(Self {
            title: required("title", title, MAX_TITLE)?,
            album_artist: None,
            year: None,
            release_type: None,
            label: None,
            musicbrainz_release_group_id: None,
            musicbrainz_release_id: None,
            release_date: None,
            release_country: None,
            compilation: None,
            provider: None,
            artwork: None,
        })
    }
    pub fn with_provider(mut self, v: Option<SourceIdentity>) -> Self {
        self.provider = v;
        self
    }
    pub fn provider(&self) -> Option<&SourceIdentity> {
        self.provider.as_ref()
    }
    pub fn with_artwork(mut self, v: Option<ArtworkRef>) -> Self {
        self.artwork = v;
        self
    }
    pub fn artwork(&self) -> Option<&ArtworkRef> {
        self.artwork.as_ref()
    }
    pub fn with_album_artist(mut self, v: ArtistCredit) -> Self {
        self.album_artist = Some(v);
        self
    }
    pub fn with_year(mut self, v: Option<i32>) -> Result<Self, ValidationError> {
        self.year = checked_year(v)?;
        Ok(self)
    }
    pub fn with_release_type(mut self, v: Option<String>) -> Result<Self, ValidationError> {
        self.release_type = canonical_release_type(v)?;
        Ok(self)
    }
    pub fn with_label(mut self, v: Option<String>) -> Result<Self, ValidationError> {
        self.label = optional("label", v, MAX_TEXT)?;
        Ok(self)
    }
    pub fn with_release_group_id(mut self, v: Option<String>) -> Result<Self, ValidationError> {
        self.musicbrainz_release_group_id =
            optional("musicbrainz_release_group_id", v, MAX_IDENTIFIER)?;
        Ok(self)
    }
    pub fn with_release_id(mut self, v: Option<String>) -> Result<Self, ValidationError> {
        self.musicbrainz_release_id = optional("musicbrainz_release_id", v, MAX_IDENTIFIER)?;
        Ok(self)
    }
    pub fn with_release_date(mut self, v: Option<PartialDate>) -> Self {
        self.release_date = v;
        self
    }
    pub fn with_release_country(mut self, v: Option<String>) -> Self {
        self.release_country = optional("release_country", v, MAX_COUNTRY).ok().flatten();
        self
    }
    pub fn with_compilation(mut self, v: Option<bool>) -> Self {
        self.compilation = v;
        self
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn album_artist(&self) -> Option<&ArtistCredit> {
        self.album_artist.as_ref()
    }
    pub fn year(&self) -> Option<i32> {
        self.year
    }
    pub fn release_type(&self) -> Option<&str> {
        self.release_type.as_deref()
    }
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
    pub fn musicbrainz_release_group_id(&self) -> Option<&str> {
        self.musicbrainz_release_group_id.as_deref()
    }
    pub fn musicbrainz_release_id(&self) -> Option<&str> {
        self.musicbrainz_release_id.as_deref()
    }
    pub fn release_date(&self) -> Option<PartialDate> {
        self.release_date
    }
    pub fn release_country(&self) -> Option<&str> {
        self.release_country.as_deref()
    }
    pub fn compilation(&self) -> Option<bool> {
        self.compilation
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlbumTrack {
    disc_number: Option<u16>,
    track_number: Option<u16>,
    position: u32,
    disc_total: Option<u16>,
    track_total: Option<u16>,
}

impl AlbumTrack {
    pub fn new(
        disc_number: Option<u16>,
        track_number: Option<u16>,
        position: u32,
    ) -> Result<Self, ValidationError> {
        for (field, value) in [("disc_number", disc_number), ("track_number", track_number)] {
            if value == Some(0) {
                return Err(ValidationError::OutOfRange {
                    field,
                    min: 1,
                    max: i64::from(u16::MAX),
                });
            }
        }
        Ok(Self {
            disc_number,
            track_number,
            position,
            disc_total: None,
            track_total: None,
        })
    }
    pub fn unplaced() -> Self {
        Self {
            disc_number: None,
            track_number: None,
            position: 0,
            disc_total: None,
            track_total: None,
        }
    }
    pub fn with_totals(mut self, disc_total: Option<u16>, track_total: Option<u16>) -> Self {
        self.disc_total = disc_total.filter(|t| *t >= 1);
        self.track_total = track_total.filter(|t| *t >= 1);
        self
    }
    pub fn disc_number(&self) -> Option<u16> {
        self.disc_number
    }
    pub fn track_number(&self) -> Option<u16> {
        self.track_number
    }
    pub fn position(&self) -> u32 {
        self.position
    }
    pub fn disc_total(&self) -> Option<u16> {
        self.disc_total
    }
    pub fn track_total(&self) -> Option<u16> {
        self.track_total
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumSummary {
    album: Album,
    album_artist: Option<Artist>,
    track_count: u32,
    duration_ms: u64,
    created_at: chrono::DateTime<chrono::Utc>,
    state: LibraryState,
    match_quality: Option<MatchQuality>,
}

impl AlbumSummary {
    pub fn new(
        album: Album,
        album_artist: Option<Artist>,
        track_count: u32,
        duration_ms: u64,
        created_at: chrono::DateTime<chrono::Utc>,
    ) -> Self {
        Self {
            album,
            album_artist,
            track_count,
            duration_ms,
            created_at,
            state: LibraryState::default(),
            match_quality: None,
        }
    }
    pub fn with_state(mut self, state: LibraryState) -> Self {
        self.state = state;
        self
    }
    pub fn with_match_quality(mut self, q: Option<MatchQuality>) -> Self {
        self.match_quality = q;
        self
    }
    pub fn match_quality(&self) -> Option<MatchQuality> {
        self.match_quality
    }
    pub fn state(&self) -> LibraryState {
        self.state
    }
    pub fn album(&self) -> &Album {
        &self.album
    }
    pub fn album_artist(&self) -> Option<&Artist> {
        self.album_artist.as_ref()
    }
    pub fn track_count(&self) -> u32 {
        self.track_count
    }
    pub fn duration_ms(&self) -> u64 {
        self.duration_ms
    }
    pub fn created_at(&self) -> chrono::DateTime<chrono::Utc> {
        self.created_at
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumPage {
    pub albums: Vec<AlbumSummary>,
    pub total: u32,
}

define_str_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub enum AlbumOrder {
        #[default] Name => "name",
        AlbumArtist => "album_artist",
        Artist => "artist",
        Duration => "duration",
        SongCount => "song_count",
        MaxYear => "max_year",
        DateAdded => "date_added",
        StarredAt => "starred_at",
        Rating => "rating",
        PlayCount => "play_count",
        PlayDate => "play_date",
        Random => "random",
        RecentlyAdded => "recently_added",
    }
}

impl AlbumOrder {
    pub fn default_direction(self) -> SortDirection {
        match self {
            Self::SongCount
            | Self::MaxYear
            | Self::DateAdded
            | Self::StarredAt
            | Self::Rating
            | Self::PlayCount
            | Self::PlayDate
            | Self::RecentlyAdded => SortDirection::Descending,
            _ => SortDirection::Ascending,
        }
    }
}

define_str_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub enum AlbumListScope {
        #[default] Engaged => "engaged",
        EngagedOrDiscovered => "engaged_or_discovered",
        Owned => "owned",
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlbumListFilter {
    scope: AlbumListScope,
    name: Option<FullTextSelector>,
    artist_id: Option<IdSet<ArtistId>>,
    album_artist_id: Option<IdSet<ArtistId>>,
    artists_id: Option<IdSet<ArtistId>>,
    role: Option<RoleSet>,
    genre: Option<IdSet<SelectorText>>,
    year: Option<Range<i32>>,
    compilation: Option<bool>,
    starred: Option<bool>,
    has_rating: Option<bool>,
    rating: Option<Range<u8>>,
    play_count: Option<Range<u32>>,
    recently_played: Option<bool>,
    date_added: Option<Range<chrono::DateTime<chrono::Utc>>>,
    missing: Option<bool>,
    library_id: Option<IdSet<LibraryId>>,
    sort_direction: Option<SortDirection>,
    random_seed: Option<RandomSeed>,
}

define_filter_methods! {
    AlbumListFilter {
        copy scope(with_scope): AlbumListScope;
        copy year(with_year): Option<Range<i32>>;
        copy compilation(with_compilation): Option<bool>;
        copy starred(with_starred): Option<bool>;
        copy has_rating(with_has_rating): Option<bool>;
        copy rating(with_rating): Option<Range<u8>>;
        copy play_count(with_play_count): Option<Range<u32>>;
        copy recently_played(with_recently_played): Option<bool>;
        copy date_added(with_date_added): Option<Range<chrono::DateTime<chrono::Utc>>>;
        copy missing(with_missing): Option<bool>;
        copy sort_direction(with_sort_direction): Option<SortDirection>;
        copy random_seed(with_random_seed): Option<RandomSeed>;
        opt_ref name(with_name): FullTextSelector;
        opt_ref artist_id(with_artist_id): IdSet<ArtistId>;
        opt_ref album_artist_id(with_album_artist_id): IdSet<ArtistId>;
        opt_ref artists_id(with_artists_id): IdSet<ArtistId>;
        opt_ref role(with_role): RoleSet;
        opt_ref genre(with_genre): IdSet<SelectorText>;
        opt_ref library_id(with_library_id): IdSet<LibraryId>;
    }
}

impl AlbumListFilter {
    pub fn resolved_direction(&self, order: AlbumOrder) -> SortDirection {
        self.sort_direction
            .unwrap_or_else(|| order.default_direction())
    }
    pub fn resolved_seed(&self, order: AlbumOrder) -> Result<Option<RandomSeed>, ValidationError> {
        match (order, self.random_seed) {
            (AlbumOrder::Random, seed) => Ok(seed),
            (_, Some(_)) => Err(ValidationError::Invalid {
                field: "random_seed",
            }),
            (_, None) => Ok(None),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumEntry {
    track: Track,
    membership: AlbumTrack,
    state: LibraryState,
    sources: Vec<SourceIdentity>,
    representation: Option<SourceRepresentationFacts>,
}

impl AlbumEntry {
    pub fn new(track: Track, membership: AlbumTrack) -> Self {
        Self {
            track,
            membership,
            state: LibraryState::default(),
            sources: Vec::new(),
            representation: None,
        }
    }
    pub fn with_state(mut self, state: LibraryState) -> Self {
        self.state = state;
        self
    }
    pub fn with_sources(mut self, sources: Vec<SourceIdentity>) -> Self {
        self.sources = sources;
        self
    }
    pub fn with_representation(mut self, r: Option<SourceRepresentationFacts>) -> Self {
        self.representation = r;
        self
    }
    pub fn state(&self) -> LibraryState {
        self.state
    }
    pub fn sources(&self) -> &[SourceIdentity] {
        &self.sources
    }
    pub fn representation(&self) -> Option<&SourceRepresentationFacts> {
        self.representation.as_ref()
    }
    pub fn track(&self) -> &Track {
        &self.track
    }
    pub fn into_track(self) -> Track {
        self.track
    }
    pub fn membership(&self) -> &AlbumTrack {
        &self.membership
    }
    pub fn track_view(&self, album: &AlbumSummary) -> TrackView {
        TrackView::new(
            self.track.clone(),
            Some(album.album().clone()),
            Some(self.membership),
            album.album_artist().map(|a| a.name().to_owned()),
            self.state,
            self.sources.clone(),
        )
        .with_representation(self.representation.clone())
    }
}

fn canonical_release_type(value: Option<String>) -> Result<Option<String>, ValidationError> {
    Ok(optional("release_type", value, MAX_IDENTIFIER)?.map(|s| s.to_lowercase()))
}

fn checked_year(year: Option<i32>) -> Result<Option<i32>, ValidationError> {
    if let Some(y) = year
        && !(MIN_YEAR..=MAX_YEAR).contains(&i64::from(y))
    {
        return Err(ValidationError::OutOfRange {
            field: "year",
            min: MIN_YEAR,
            max: MAX_YEAR,
        });
    }
    Ok(year)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::domain::{ProviderId, SourceScope, TrackId, TrackMetadata};

    #[test]
    fn album_identity_round_trips() {
        let id = AlbumId::new();
        assert_eq!(id.to_string().parse::<AlbumId>().unwrap(), id);
    }

    #[test]
    fn album_metadata_trims_and_bounds_optional_fields() {
        let metadata = AlbumMetadata::new("  Discovery ".to_owned())
            .unwrap()
            .with_album_artist(ArtistCredit::new("Daft Punk".to_owned(), None).unwrap())
            .with_year(Some(2001))
            .unwrap()
            .with_release_type(Some(" album ".to_owned()))
            .unwrap()
            .with_label(Some("  ".to_owned()))
            .unwrap()
            .with_release_group_id(Some("rg-1".to_owned()))
            .unwrap();

        assert_eq!(metadata.title(), "Discovery");
        assert_eq!(metadata.album_artist().unwrap().name(), "Daft Punk");
        assert_eq!(metadata.year(), Some(2001));
        assert_eq!(metadata.release_type(), Some("album"));
        assert_eq!(metadata.label(), None);
        assert_eq!(metadata.musicbrainz_release_group_id(), Some("rg-1"));
    }

    #[test]
    fn release_types_are_canonical_lowercase_on_both_album_types() {
        let metadata = AlbumMetadata::new("Single".to_owned())
            .unwrap()
            .with_release_type(Some("  SINGLE ".to_owned()))
            .unwrap();
        assert_eq!(metadata.release_type(), Some("single"));

        let album = Album::new(
            AlbumId::new(),
            "Single".to_owned(),
            None,
            None,
            Some("EP".to_owned()),
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(album.release_type(), Some("ep"));
    }

    #[test]
    fn album_rejects_empty_titles_and_out_of_range_years() {
        assert!(matches!(
            AlbumMetadata::new("  ".to_owned()),
            Err(ValidationError::Empty { field: "title" })
        ));
        assert!(matches!(
            AlbumMetadata::new("Album".to_owned())
                .unwrap()
                .with_year(Some(999)),
            Err(ValidationError::OutOfRange { field: "year", .. })
        ));
    }

    #[test]
    fn album_track_rejects_zero_numbering() {
        assert!(matches!(
            AlbumTrack::new(Some(0), Some(1), 0),
            Err(ValidationError::OutOfRange {
                field: "disc_number",
                ..
            })
        ));
        assert!(matches!(
            AlbumTrack::new(None, Some(0), 0),
            Err(ValidationError::OutOfRange {
                field: "track_number",
                ..
            })
        ));
        assert_eq!(AlbumTrack::new(None, Some(3), 2).unwrap().position(), 2);
    }

    #[test]
    fn a_partial_date_states_only_what_the_tag_text_did() {
        let year = PartialDate::parse("1987").unwrap();
        assert_eq!(year.precision(), DatePrecision::Year);
        assert_eq!(
            year.date(),
            chrono::NaiveDate::from_ymd_opt(1987, 1, 1).unwrap()
        );
        assert_eq!(year.year(), 1987);
        assert_eq!(year.as_str(), "1987");

        let month = PartialDate::parse("1987-06").unwrap();
        assert_eq!(month.precision(), DatePrecision::Month);
        assert_eq!(
            month.date(),
            chrono::NaiveDate::from_ymd_opt(1987, 6, 1).unwrap()
        );
        assert_eq!(month.as_str(), "1987-06");

        let day = PartialDate::parse("1987-06-23").unwrap();
        assert_eq!(day.precision(), DatePrecision::Day);
        assert_eq!(day.as_str(), "1987-06-23");

        let stamped = PartialDate::parse("1987-06-23T10:00:00").unwrap();
        assert_eq!(stamped.precision(), DatePrecision::Day);
        assert_eq!(stamped.as_str(), "1987-06-23");
    }

    #[test]
    fn a_year_only_tag_never_gains_a_day_claim() {
        for text in ["1987", "1987", " 1987 "] {
            assert_eq!(
                PartialDate::parse(text).unwrap().precision(),
                DatePrecision::Year
            );
        }
    }

    #[test]
    fn an_unparsable_date_is_absence() {
        for text in [
            "",
            "  ",
            "not a date",
            "87",
            "1987-13",
            "1987-02-30",
            "1987-00-00",
            "1987-06-23-01",
            "999",
            "3001",
        ] {
            assert_eq!(PartialDate::parse(text), None, "{text}");
        }
    }

    #[test]
    fn date_precisions_round_trip_through_their_stored_form() {
        for (precision, stored) in [
            (DatePrecision::Year, "year"),
            (DatePrecision::Month, "month"),
            (DatePrecision::Day, "day"),
        ] {
            assert_eq!(precision.as_str(), stored);
            assert_eq!(DatePrecision::parse(stored), Some(precision));
        }

        assert_eq!(DatePrecision::parse("century"), None);
    }

    #[test]
    fn album_metadata_keeps_the_new_release_facts_and_drops_an_over_long_country() {
        let metadata = AlbumMetadata::new("Discovery".to_owned())
            .unwrap()
            .with_release_date(PartialDate::parse("2001-03"))
            .with_release_country(Some("  US ".to_owned()))
            .with_compilation(Some(true));

        assert_eq!(metadata.release_date().unwrap().as_str(), "2001-03");
        assert_eq!(metadata.release_country(), Some("US"));
        assert_eq!(metadata.compilation(), Some(true));

        let absent = AlbumMetadata::new("Discovery".to_owned())
            .unwrap()
            .with_release_date(None)
            .with_release_country(None)
            .with_compilation(None);
        assert_eq!(absent.release_date(), None);
        assert_eq!(absent.release_country(), None);
        assert_eq!(absent.compilation(), None);

        let over_long = AlbumMetadata::new("Discovery".to_owned())
            .unwrap()
            .with_release_country(Some("x".repeat(121)));
        assert_eq!(over_long.release_country(), None);
    }

    #[test]
    fn membership_totals_keep_only_stated_values() {
        let placed = AlbumTrack::new(Some(1), Some(3), 2)
            .unwrap()
            .with_totals(Some(2), Some(12));
        assert_eq!(placed.disc_total(), Some(2));
        assert_eq!(placed.track_total(), Some(12));

        let absent = AlbumTrack::new(Some(1), Some(3), 2).unwrap();
        assert_eq!(absent.disc_total(), None);
        assert_eq!(absent.track_total(), None);

        let zero = AlbumTrack::new(Some(1), Some(3), 2)
            .unwrap()
            .with_totals(Some(0), Some(0));
        assert_eq!(zero.disc_total(), None);
        assert_eq!(zero.track_total(), None);
    }

    #[test]
    fn an_album_entry_view_takes_the_supplied_album_and_its_membership() {
        let track = Track::new(
            TrackId::new(),
            TrackMetadata::from_names(
                "Instant Crush".to_owned(),
                vec!["Daft Punk".to_owned()],
                Some(337_000),
            )
            .unwrap(),
        );
        let source = SourceIdentity::new(
            ProviderId::new("local".to_owned()).unwrap(),
            SourceScope::Named("/music".to_owned()),
            "instant-crush.flac".to_owned(),
        )
        .unwrap();
        let facts = SourceRepresentationFacts {
            source: source.clone(),
            content_type: Some("audio/flac".to_owned()),
            suffix: Some("flac".to_owned()),
            container: None,
            codec: None,
            size_bytes: Some(4_000),
            bitrate_kbps: None,
            sample_rate_hz: None,
            bit_depth: None,
            channels: None,
        };
        let entry = AlbumEntry::new(track.clone(), AlbumTrack::new(Some(1), Some(3), 2).unwrap())
            .with_sources(vec![source.clone()])
            .with_representation(Some(facts.clone()));
        let album = Album::new(
            AlbumId::new(),
            "Discovery".to_owned(),
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let summary = AlbumSummary::new(
            album.clone(),
            Some(Artist::new(ArtistId::new(), "Daft Punk".to_owned(), None, None).unwrap()),
            1,
            337_000,
            chrono::Utc::now(),
        );

        let view = entry.track_view(&summary);

        assert_eq!(view.track().id(), track.id());
        assert_eq!(view.album(), Some(&album));
        assert_eq!(view.album_artist(), Some("Daft Punk"));
        assert_eq!(view.membership().unwrap().disc_number(), Some(1));
        assert_eq!(view.membership().unwrap().track_number(), Some(3));
        assert_eq!(view.sources(), &[source]);
        assert_eq!(view.representation(), Some(&facts));
    }

    #[test]
    fn album_orders_round_trip_through_their_native_names() {
        for order in AlbumOrder::ALL {
            assert_eq!(AlbumOrder::parse(order.as_str()), Some(order));
        }

        assert_eq!(AlbumOrder::parse("albumartist"), None);
        assert_eq!(AlbumOrder::parse("songCount"), None);
        assert_eq!(AlbumOrder::parse("explicitStatus"), None);
        assert_eq!(AlbumOrder::parse("Name"), None);
    }

    #[test]
    fn album_orders_carry_their_natural_direction() {
        for order in [
            AlbumOrder::Name,
            AlbumOrder::AlbumArtist,
            AlbumOrder::Artist,
            AlbumOrder::Duration,
            AlbumOrder::Random,
        ] {
            assert_eq!(
                order.default_direction(),
                SortDirection::Ascending,
                "{order:?}"
            );
        }

        for order in [
            AlbumOrder::SongCount,
            AlbumOrder::MaxYear,
            AlbumOrder::DateAdded,
            AlbumOrder::StarredAt,
            AlbumOrder::Rating,
            AlbumOrder::PlayCount,
            AlbumOrder::PlayDate,
            AlbumOrder::RecentlyAdded,
        ] {
            assert_eq!(
                order.default_direction(),
                SortDirection::Descending,
                "{order:?}"
            );
        }
    }

    #[test]
    fn album_filters_default_to_an_absent_engaged_filter() {
        let filter = AlbumListFilter::new();

        assert_eq!(filter.scope(), AlbumListScope::Engaged);
        assert_eq!(
            filter.resolved_direction(AlbumOrder::Name),
            SortDirection::Ascending
        );
        assert_eq!(
            filter.resolved_direction(AlbumOrder::Rating),
            SortDirection::Descending
        );
        assert_eq!(filter.resolved_seed(AlbumOrder::Name).unwrap(), None);
        assert!(matches!(
            filter
                .clone()
                .with_random_seed(Some(RandomSeed::new(7)))
                .resolved_seed(AlbumOrder::Name),
            Err(ValidationError::Invalid {
                field: "random_seed"
            })
        ));
        assert_eq!(
            filter
                .with_random_seed(Some(RandomSeed::new(7)))
                .resolved_seed(AlbumOrder::Random)
                .unwrap(),
            Some(RandomSeed::new(7))
        );
    }

    #[test]
    fn album_scopes_round_trip_through_their_native_names() {
        assert_eq!(
            AlbumListScope::parse("engaged"),
            Some(AlbumListScope::Engaged)
        );
        assert_eq!(AlbumListScope::parse("owned"), Some(AlbumListScope::Owned));
        assert_eq!(
            AlbumListScope::parse("engaged_or_discovered"),
            Some(AlbumListScope::EngagedOrDiscovered)
        );
        assert_eq!(AlbumListScope::parse("all"), None);
        assert_eq!(AlbumListScope::default(), AlbumListScope::Engaged);
    }
}
