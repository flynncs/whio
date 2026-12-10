// api shapes to the view models the screens render.
import { artistLine, artworkUrl, type Album, type Artist, type Track } from '@api/media'
import type { RowView, TileView } from '@/lib/types'

export const albumHref = (id: string) => `/albums/${id}`
export const artistHref = (id: string) => `/artists/${id}`

export const albumTile = (a: Album, sub = a.album_artist?.name ?? (a.year ? String(a.year) : 'album')): TileView => ({
  id: a.id,
  title: a.name,
  sub,
  cover: artworkUrl(a.id, 'album', 200),
  href: albumHref(a.id),
})

export const artistTile = (a: Artist): TileView => ({
  id: a.id,
  title: a.name,
  sub: `${a.album_count} ${a.album_count === 1 ? 'album' : 'albums'}`,
  cover: artworkUrl(a.id, 'artist', 200),
  href: artistHref(a.id),
  round: true,
})

export const artistRow = (a: Artist): RowView => ({ ...artistTile(a), meta: a.play_count ? `${a.play_count}×` : undefined })

export const trackRow = (t: Track, meta?: string): RowView => ({
  id: t.id,
  title: t.title,
  sub: artistLine(t),
  cover: artworkUrl(t.id, 'track', 40),
  href: t.album ? albumHref(t.album.id) : undefined,
  meta,
})
