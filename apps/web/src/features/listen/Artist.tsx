import { useParams } from '@tanstack/react-router'
import { Play, Shuffle } from 'lucide-react'
import { artworkUrl, toTrackView } from '@api/media'
import { TrackTable } from '@/components/track-table'
import { Artwork } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Fact, FactLabel, FactValue, Facts } from '@/components/ui/facts'
import { Hero, HeroActions, HeroArt, HeroContent, HeroEyebrow, HeroTitle } from '@/components/ui/hero'
import { Page, PageBody } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import type { TileView, TrackView } from '@/lib/types'
import { currentTrack, player, usePlayer } from '@/player'
import { useArtist, useTracks } from './api'
import { usePlayFrom } from './actions'
import { albumTile } from './map'
import { Failed, Tiles } from './parts'

export interface ArtistViewProps {
  name: string
  cover?: string
  facts: Array<[string, string]>
  top: TrackView[]
  albums: TileView[]
  playingId?: string
  onPlayAll?: () => void
  onShuffle?: () => void
  onPlayTop?: (index: number) => void
  onPlayAlbum?: (id: string) => void
}

export function ArtistView({ name, cover, facts, top, albums, playingId, onPlayAll, onShuffle, onPlayTop, onPlayAlbum }: ArtistViewProps) {
  return (
    <Page aria-label={name}>
      <Pane surface="wash" className="flex-none">
        <Hero>
          <HeroArt><Artwork src={cover} size={200} shape="round" lift alt={name} /></HeroArt>
          <HeroContent>
            <HeroEyebrow>artist</HeroEyebrow>
            <HeroTitle>{name}</HeroTitle>
            <HeroActions>
              <Button variant="primary" onPress={onPlayAll}><Play className="fill-current" />Play</Button>
              <Button onPress={onShuffle}><Shuffle />Shuffle</Button>
            </HeroActions>
          </HeroContent>
          <Facts>{facts.map(([k, v]) => <Fact key={k}><FactLabel>{k}</FactLabel><FactValue>{v}</FactValue></Fact>)}</Facts>
        </Hero>
      </Pane>
      <PageBody>
        {top.length > 0 && (
          <Pane>
            <PaneLabel>most played</PaneLabel>
            <PaneContent>
              <TrackTable tracks={top} art columns={['album', 'plays']} aria-label={`Most played by ${name}`} playingId={playingId} onPlay={(id) => onPlayTop?.(top.findIndex((t) => t.id === id))} />
            </PaneContent>
          </Pane>
        )}
        <Pane>
          <PaneLabel>albums</PaneLabel>
          <PaneContent><Tiles items={albums} layout="wrap" onPlay={onPlayAlbum} /></PaneContent>
        </Pane>
      </PageBody>
    </Page>
  )
}

export function Artist() {
  const { id } = useParams({ strict: false }) as { id: string }
  const artist = useArtist(id)
  const top = useTracks({ artists_id: id, order: 'play_count', direction: 'desc', limit: 10 })
  const playingId = usePlayer((s) => currentTrack(s)?.id)
  const playFrom = usePlayFrom()
  if (artist.error) return <Page aria-label="Artist"><Pane><PaneContent><Failed error={artist.error} /></PaneContent></Pane></Page>
  if (!artist.data) return <Page aria-label="Artist" />
  const { artist: a, albums } = artist.data
  const played = top.data?.items.filter((t) => t.play_count > 0) ?? []
  return (
    <ArtistView
      name={a.name}
      cover={artworkUrl(a.id, 'artist', 200)}
      facts={[['albums', String(a.album_count)], ...(a.song_count != null ? [['tracks', String(a.song_count)] as [string, string]] : []), ['plays', String(a.play_count)]]}
      top={played.map(toTrackView)}
      albums={albums.map((al) => albumTile(al, al.year ? String(al.year) : 'album'))}
      playingId={playingId}
      onPlayAll={() => void playFrom.artist(id)}
      onShuffle={() => void playFrom.artist(id, true)}
      onPlayTop={(i) => player.play(played, i)}
      onPlayAlbum={(albumId) => void playFrom.album(albumId)}
    />
  )
}
