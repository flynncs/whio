// urls for audio and art, and the mapping from api tracks to the TrackView the ui renders.
import type { TrackView } from '@/lib/types'
import type { Schemas } from './client'

export type Track = Schemas['TrackPageItem']
export type Album = Schemas['AlbumPageItem']
export type Artist = Schemas['ArtistPageItem']

/** cover art for a track, an album (`al-`) or an artist (`ar-`). size is the longest edge in css pixels. */
export function artworkUrl(id: string, kind: 'track' | 'album' | 'artist' = 'track', size = 300): string {
  const cover = kind === 'album' ? `al-${id}` : kind === 'artist' ? `ar-${id}` : id
  return coverUrl(cover, size)
}

/** a playlist's cover: its own art or a mosaic of its tracks. the revision makes it change when the tracks do. */
export const playlistArtworkUrl = (id: string, revision?: number, size = 300) => coverUrl(revision == null ? `pl-${id}` : `pl-${id}-r${revision}`, size)

function coverUrl(cover: string, size: number) {
  // ask for twice the size so it stays sharp on high density screens
  return `/playback/tracks/${encodeURIComponent(cover)}/artwork?size=${size * 2}`
}

export const hlsUrl = (id: string) => `/playback/tracks/${encodeURIComponent(id)}/hls/playlist.m3u8`
export const streamUrl = (id: string) => `/playback/tracks/${encodeURIComponent(id)}/stream`

/** 3:58, or 1:02:10 past an hour. */
export function clock(ms?: number | null): string {
  if (ms == null) return '—'
  const s = Math.round(ms / 1000)
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  const sec = String(s % 60).padStart(2, '0')
  return h ? `${h}:${String(m).padStart(2, '0')}:${sec}` : `${m}:${sec}`
}

/** 38 min, 2 h 10 min. */
export function length(ms: number): string {
  const min = Math.round(ms / 60000)
  return min < 60 ? `${min} min` : `${Math.floor(min / 60)} h ${min % 60} min`
}

export function toTrackView(t: Track): TrackView {
  const [artist = 'Unknown artist', ...rest] = t.artists
  return {
    id: t.id,
    title: t.title,
    artist,
    featuring: rest.length ? rest.join(', ') : undefined,
    album: t.album?.title,
    duration: clock(t.duration_ms),
    plays: t.play_count,
    loved: t.starred,
    cover: artworkUrl(t.id, 'track', 40),
    unavailable: t.availability === 'unavailable' ? 'not available right now' : undefined,
    source: t.ownership === 'owned' ? 'disk' : 'online',
  }
}

/** "Pōkeka, Ana Kerei" */
export const artistLine = (t: Track) => t.artists.join(', ') || 'Unknown artist'
