use chrono::{DateTime, Utc};

use super::{
    AlbumId, ArtistId, FullTextSelector, IdSet, RandomSeed, Range, RoleSet, SelectorText,
    SortDirection, TrackView, ValidationError,
};
use crate::library::library::LibraryId;

pub const MAX_PAGE_LIMIT: u32 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PageLimit(u16);

impl PageLimit {
    pub fn new(value: u32) -> Result<Self, ValidationError> {
        let err = || ValidationError::OutOfRange {
            field: "limit",
            min: 1,
            max: i64::from(MAX_PAGE_LIMIT),
        };
        if !(1..=MAX_PAGE_LIMIT).contains(&value) {
            return Err(err());
        }
        Ok(Self(u16::try_from(value).map_err(|_| err())?))
    }
    pub fn get(self) -> u32 {
        u32::from(self.0)
    }
}

define_str_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub enum TrackOrder {
        #[default] Title => "title",
        Id => "id",
        Album => "album",
        Track => "track",
        Artist => "artist",
        AlbumArtist => "album_artist",
        Duration => "duration",
        Genre => "genre",
        Year => "year",
        ReleaseYear => "release_year",
        DateAdded => "date_added",
        StarredAt => "starred_at",
        Rating => "rating",
        PlayCount => "play_count",
        PlayDate => "play_date",
        Channels => "channels",
        Random => "random",
        RecentlyAdded => "recently_added",
    }
}

impl TrackOrder {
    pub fn default_direction(self) -> SortDirection {
        match self {
            Self::DateAdded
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
    pub enum TrackListScope {
        #[default] Engaged => "engaged",
        Owned => "owned",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrackListFilter {
    scope: TrackListScope,
    title: Option<FullTextSelector>,
    provider_discovered: bool,
    album_id: Option<IdSet<AlbumId>>,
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
    date_added: Option<Range<DateTime<Utc>>>,
    missing: Option<bool>,
    path: Option<SelectorText>,
    duration: Option<Range<u64>>,
    track_number: Option<Range<u16>>,
    disc_number: Option<Range<u16>>,
    disc_total: Option<Range<u16>>,
    track_total: Option<Range<u16>>,
    bitrate: Option<Range<i64>>,
    bitdepth: Option<Range<i64>>,
    samplerate: Option<Range<i64>>,
    size: Option<Range<i64>>,
    channels: Option<Range<u16>>,
    codec: Option<SelectorText>,
    filetype: Option<SelectorText>,
    library_id: Option<IdSet<LibraryId>>,
    sort_direction: Option<SortDirection>,
    random_seed: Option<RandomSeed>,
}

define_filter_methods! {
    TrackListFilter {
        copy scope(with_scope): TrackListScope;
        copy provider_discovered(with_provider_discovered): bool;
        copy year(with_year): Option<Range<i32>>;
        copy compilation(with_compilation): Option<bool>;
        copy starred(with_starred): Option<bool>;
        copy has_rating(with_has_rating): Option<bool>;
        copy rating(with_rating): Option<Range<u8>>;
        copy play_count(with_play_count): Option<Range<u32>>;
        copy recently_played(with_recently_played): Option<bool>;
        copy date_added(with_date_added): Option<Range<DateTime<Utc>>>;
        copy missing(with_missing): Option<bool>;
        copy duration(with_duration): Option<Range<u64>>;
        copy track_number(with_track_number): Option<Range<u16>>;
        copy disc_number(with_disc_number): Option<Range<u16>>;
        copy disc_total(with_disc_total): Option<Range<u16>>;
        copy track_total(with_track_total): Option<Range<u16>>;
        copy bitrate(with_bitrate): Option<Range<i64>>;
        copy bitdepth(with_bitdepth): Option<Range<i64>>;
        copy samplerate(with_samplerate): Option<Range<i64>>;
        copy size(with_size): Option<Range<i64>>;
        copy channels(with_channels): Option<Range<u16>>;
        copy sort_direction(with_sort_direction): Option<SortDirection>;
        copy random_seed(with_random_seed): Option<RandomSeed>;
        opt_ref title(with_title): FullTextSelector;
        opt_ref album_id(with_album_id): IdSet<AlbumId>;
        opt_ref album_artist_id(with_album_artist_id): IdSet<ArtistId>;
        opt_ref artists_id(with_artists_id): IdSet<ArtistId>;
        opt_ref role(with_role): RoleSet;
        opt_ref genre(with_genre): IdSet<SelectorText>;
        opt_ref path(with_path): SelectorText;
        opt_ref codec(with_codec): SelectorText;
        opt_ref filetype(with_filetype): SelectorText;
        opt_ref library_id(with_library_id): IdSet<LibraryId>;
    }
}

impl TrackListFilter {
    pub fn resolved_direction(&self, order: TrackOrder) -> SortDirection {
        self.sort_direction
            .unwrap_or_else(|| order.default_direction())
    }
    pub fn resolved_seed(&self, order: TrackOrder) -> Result<Option<RandomSeed>, ValidationError> {
        match (order, self.random_seed) {
            (TrackOrder::Random, seed) => Ok(seed),
            (_, Some(_)) => Err(ValidationError::Invalid {
                field: "random_seed",
            }),
            (_, None) => Ok(None),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackPage {
    items: Vec<TrackView>,
    total: u32,
}

impl TrackPage {
    pub fn new(items: Vec<TrackView>, total: u32) -> Self {
        Self { items, total }
    }
    pub fn items(&self) -> &[TrackView] {
        &self.items
    }
    pub fn total(&self) -> u32 {
        self.total
    }
    pub fn into_parts(self) -> (Vec<TrackView>, u32) {
        (self.items, self.total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_limit_rejects_zero_and_above_max() {
        assert_eq!(PageLimit::new(1).unwrap().get(), 1);
        assert_eq!(
            PageLimit::new(MAX_PAGE_LIMIT).unwrap().get(),
            MAX_PAGE_LIMIT
        );

        for value in [0, MAX_PAGE_LIMIT + 1] {
            assert!(
                matches!(
                    PageLimit::new(value),
                    Err(ValidationError::OutOfRange {
                        field: "limit",
                        min: 1,
                        max: 500,
                    })
                ),
                "limit {value} is rejected"
            );
        }
    }

    #[test]
    fn order_names_parse_exactly_and_never_fall_back() {
        for order in TrackOrder::ALL {
            assert_eq!(TrackOrder::parse(order.as_str()), Some(order));
        }

        assert_eq!(TrackOrder::ALL.len(), 18);
        assert_eq!(TrackOrder::parse("bpm"), None);
        assert_eq!(TrackOrder::parse("comment"), None);
        assert_eq!(TrackOrder::parse("explicitStatus"), None);
        assert_eq!(TrackOrder::parse("Title"), None);
        assert_eq!(TrackOrder::parse("order_album_artist_name"), None);
        assert_eq!(TrackOrder::parse("releaseYear"), None);
        assert_eq!(TrackOrder::parse("createdAt"), None);
        assert_eq!(TrackOrder::parse(""), None);
    }

    #[test]
    fn every_order_has_its_natural_direction() {
        for order in [
            TrackOrder::DateAdded,
            TrackOrder::StarredAt,
            TrackOrder::Rating,
            TrackOrder::PlayCount,
            TrackOrder::PlayDate,
            TrackOrder::RecentlyAdded,
        ] {
            assert_eq!(
                order.default_direction(),
                SortDirection::Descending,
                "{order:?}"
            );
        }

        for order in [TrackOrder::Title, TrackOrder::Album, TrackOrder::Year] {
            assert_eq!(
                order.default_direction(),
                SortDirection::Ascending,
                "{order:?}"
            );
        }
    }

    #[test]
    fn the_filter_defaults_to_the_engaged_scope_natural_direction_and_no_seed() {
        let filter = TrackListFilter::new();
        assert_eq!(filter.scope(), TrackListScope::Engaged);
        assert_eq!(filter.sort_direction(), None);
        assert_eq!(filter.random_seed(), None);
        assert_eq!(
            filter.resolved_direction(TrackOrder::Rating),
            SortDirection::Descending
        );
        assert_eq!(
            filter.resolved_direction(TrackOrder::Title),
            SortDirection::Ascending
        );
        assert_eq!(
            filter
                .clone()
                .with_sort_direction(Some(SortDirection::Descending))
                .resolved_direction(TrackOrder::Title),
            SortDirection::Descending
        );
        assert_eq!(filter.resolved_seed(TrackOrder::Title).unwrap(), None);
    }

    #[test]
    fn a_seed_with_a_non_random_order_is_rejected() {
        let filter = TrackListFilter::new().with_random_seed(Some(RandomSeed::new(7)));

        assert!(matches!(
            filter.resolved_seed(TrackOrder::Title),
            Err(ValidationError::Invalid {
                field: "random_seed"
            })
        ));
        assert_eq!(
            filter.resolved_seed(TrackOrder::Random).unwrap(),
            Some(RandomSeed::new(7))
        );
        assert_eq!(
            TrackListFilter::new()
                .resolved_seed(TrackOrder::Random)
                .unwrap(),
            None
        );
    }

    #[test]
    fn selectors_are_absent_until_set() {
        let filter = TrackListFilter::new();
        assert!(filter.title().is_none());
        assert!(filter.album_id().is_none());
        assert!(filter.album_artist_id().is_none());
        assert!(filter.artists_id().is_none());
        assert!(filter.role().is_none());
        assert!(filter.genre().is_none());
        assert!(filter.year().is_none());
        assert!(filter.compilation().is_none());
        assert!(filter.starred().is_none());
        assert!(filter.has_rating().is_none());
        assert!(filter.rating().is_none());
        assert!(filter.play_count().is_none());
        assert!(filter.recently_played().is_none());
        assert!(filter.date_added().is_none());
        assert!(filter.missing().is_none());
        assert!(filter.path().is_none());
        assert!(filter.duration().is_none());
        assert!(filter.track_number().is_none());
        assert!(filter.disc_number().is_none());
        assert!(filter.disc_total().is_none());
        assert!(filter.track_total().is_none());
        assert!(filter.bitrate().is_none());
        assert!(filter.bitdepth().is_none());
        assert!(filter.samplerate().is_none());
        assert!(filter.size().is_none());
        assert!(filter.channels().is_none());
        assert!(filter.codec().is_none());
        assert!(filter.filetype().is_none());
        assert!(filter.library_id().is_none());
    }

    #[test]
    fn the_text_and_id_selectors_keep_their_typed_values() {
        let title = FullTextSelector::new("  Discovery ").unwrap();
        let genre = IdSet::new([
            SelectorText::new("Rock").unwrap().unwrap(),
            SelectorText::new("rock").unwrap().unwrap(),
        ])
        .unwrap();
        let filter = TrackListFilter::new()
            .with_title(title)
            .with_genre(Some(genre))
            .with_compilation(Some(false))
            .with_missing(Some(true));

        assert_eq!(
            filter.title().map(FullTextSelector::terms),
            Some(["discovery".to_owned()].as_slice())
        );
        assert_eq!(filter.genre().map(IdSet::len), Some(1));
        assert_eq!(filter.compilation(), Some(false));
        assert_eq!(filter.missing(), Some(true));
    }
}
