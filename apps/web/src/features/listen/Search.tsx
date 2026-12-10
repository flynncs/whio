import { useEffect, useState } from 'react'
import { useLocation, useNavigate } from '@tanstack/react-router'
import { SearchX } from 'lucide-react'
import type { Schemas } from '@api/client'
import { toTrackView, type Track } from '@api/media'
import { TrackTable } from '@/components/track-table'
import { Input } from '@/components/ui/field'
import { Page, PageBody, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import { SearchField } from '@/components/ui/search-field'
import type { RowView, TileView, TrackView } from '@/lib/types'
import { currentTrack, player, usePlayer } from '@/player'
import { useAlbums, useArtists, useSearch } from './api'
import { usePlayFrom } from './actions'
import { albumTile, artistRow } from './map'
import { Failed, Nothing, Rows, Tiles } from './parts'

export interface SearchViewProps {
  query: string
  onQuery: (q: string) => void
  tracks: TrackView[]
  albums: TileView[]
  artists: RowView[]
  /** a search has run and found nothing */
  empty?: boolean
  error?: unknown
  playingId?: string
  onPlay?: (index: number) => void
  onPlayAlbum?: (id: string) => void
}

export function SearchView({ query, onQuery, tracks, albums, artists, empty, error, playingId, onPlay, onPlayAlbum }: SearchViewProps) {
  return (
    <Page aria-label="Search">
      <PageHeader><PageHeading><PageTitle>Search</PageTitle></PageHeading></PageHeader>
      <PageBody>
        <SearchField aria-label="Search" value={query} onChange={onQuery} autoFocus className="max-w-150 touch:mx-4 touch:max-w-none">
          <Input placeholder="Tracks, albums, artists" />
        </SearchField>
        {error ? <Failed error={error} /> : empty && <Nothing icon={<SearchX />} title="Nothing found">Try fewer words, or check the spelling.</Nothing>}
        {tracks.length > 0 && (
          <Pane>
            <PaneLabel>tracks</PaneLabel>
            <PaneContent>
              <TrackTable tracks={tracks} art columns={['album', 'source']} aria-label="Tracks" playingId={playingId} onPlay={(id) => onPlay?.(tracks.findIndex((t) => t.id === id))} />
            </PaneContent>
          </Pane>
        )}
        {albums.length > 0 && (
          <Pane>
            <PaneLabel>albums</PaneLabel>
            <PaneContent><Tiles items={albums} onPlay={onPlayAlbum} className="grid-cols-6" /></PaneContent>
          </Pane>
        )}
        {artists.length > 0 && (
          <Pane>
            <PaneLabel>artists</PaneLabel>
            <PaneContent><Rows items={artists} /></PaneContent>
          </Pane>
        )}
      </PageBody>
    </Page>
  )
}

/** a search hit as a track the player can queue. search doesn't send album or plays. */
const asTrack = (r: Schemas['TrackResponse']): Track => ({
  id: r.id, title: r.title, artists: r.artists, duration_ms: r.duration_ms, starred: false, play_count: 0, ownership: r.ownership, availability: r.availability,
})

function useDebounced(value: string, ms = 250) {
  const [settled, setSettled] = useState(value)
  useEffect(() => {
    const t = setTimeout(() => setSettled(value), ms)
    return () => clearTimeout(t)
  }, [value, ms])
  return settled
}

export function Search() {
  const fromUrl = useLocation({ select: (l) => (l.search as { q?: unknown }).q })
  const navigate = useNavigate()
  const [query, setQuery] = useState(typeof fromUrl === 'string' ? fromUrl : '')
  const q = useDebounced(query.trim())
  const hits = useSearch(q)
  const albums = useAlbums({ name: q, limit: 6 }, q.length > 0)
  const artists = useArtists({ name: q, limit: 5, order: 'play_count', direction: 'desc' }, q.length > 0)
  const playingId = usePlayer((s) => currentTrack(s)?.id)
  const playFrom = usePlayFrom()
  const tracks = q ? (hits.data?.results ?? []).map(asTrack) : []
  const albumItems = q ? albums.data?.items ?? [] : []
  const artistItems = q ? artists.data?.items ?? [] : []
  const settled = !!q && !hits.isFetching && !albums.isFetching && !artists.isFetching
  useEffect(() => {
    if (q !== (typeof fromUrl === 'string' ? fromUrl : '')) void navigate({ href: q ? `/search?q=${encodeURIComponent(q)}` : '/search', replace: true })
  }, [q, fromUrl, navigate])
  return (
    <SearchView
      query={query}
      onQuery={setQuery}
      tracks={tracks.map(toTrackView)}
      albums={albumItems.map((a) => albumTile(a))}
      artists={artistItems.map(artistRow)}
      empty={settled && !tracks.length && !albumItems.length && !artistItems.length}
      error={hits.error}
      playingId={playingId}
      onPlay={(i) => player.play(tracks, i)}
      onPlayAlbum={(id) => void playFrom.album(id)}
    />
  )
}
