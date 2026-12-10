import { useParams } from '@tanstack/react-router'
import type { ReactNode } from 'react'
import { Heart, Play, Plus, Shuffle } from 'lucide-react'
import { artworkUrl, length, toTrackView } from '@api/media'
import { TrackTable } from '@/components/track-table'
import { Artwork } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Fact, FactLabel, FactValue, Facts } from '@/components/ui/facts'
import { Hero, HeroActions, HeroArt, HeroByline, HeroContent, HeroEyebrow, HeroTitle } from '@/components/ui/hero'
import { Link } from '@/components/ui/link'
import { Page, PageBody } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import type { TrackView } from '@/lib/types'
import { currentTrack, player, usePlayer } from '@/player'
import { AddToPlaylist } from '@/playlists'
import { useAlbum } from './api'
import { artistHref } from './map'
import { Failed } from './parts'

export interface AlbumViewProps {
  title: string
  year?: number | null
  cover?: string
  artist?: { name: string; href: string; cover?: string }
  loved?: boolean
  facts: Array<[string, string]>
  tracks: TrackView[]
  playingId?: string
  onPlay?: (index: number) => void
  onShuffle?: () => void
  /** more header buttons */
  actions?: ReactNode
}

export function AlbumView({ title, year, cover, artist, loved, facts, tracks, playingId, onPlay, onShuffle, actions }: AlbumViewProps) {
  return (
    <Page aria-label={title}>
      <Pane surface="wash" className="flex-none">
        <Hero>
          <HeroArt><Artwork src={cover} size={200} lift alt={`Cover of ${title}`} /></HeroArt>
          <HeroContent>
            <HeroEyebrow>album{year ? ` · ${year}` : ''}</HeroEyebrow>
            <HeroTitle>{title}</HeroTitle>
            {artist && <HeroByline><Artwork src={artist.cover} size={24} shape="round" /><Link href={artist.href}>{artist.name}</Link></HeroByline>}
            <HeroActions>
              <Button variant="primary" onPress={() => onPlay?.(0)} isDisabled={!tracks.length}><Play className="fill-current" />Play</Button>
              <Button onPress={onShuffle} isDisabled={!tracks.length}><Shuffle />Shuffle</Button>
              {actions}
              {loved && <Heart aria-label="Loved" className="size-4 self-center fill-love text-love" />}
            </HeroActions>
          </HeroContent>
          <Facts>{facts.map(([k, v]) => <Fact key={k}><FactLabel>{k}</FactLabel><FactValue>{v}</FactValue></Fact>)}</Facts>
        </Hero>
      </Pane>
      <PageBody>
        <Pane>
          <PaneLabel>tracks</PaneLabel>
          <PaneContent>
            <TrackTable tracks={tracks} aria-label={title} playingId={playingId} onPlay={(id) => onPlay?.(tracks.findIndex((t) => t.id === id))} />
          </PaneContent>
        </Pane>
      </PageBody>
    </Page>
  )
}

export function Album() {
  const { id } = useParams({ strict: false }) as { id: string }
  const album = useAlbum(id)
  const playingId = usePlayer((s) => currentTrack(s)?.id)
  if (album.error) return <Page aria-label="Album"><Pane><PaneContent><Failed error={album.error} /></PaneContent></Pane></Page>
  if (!album.data) return <Page aria-label="Album" />
  const { album: a, tracks } = album.data
  return (
    <AlbumView
      title={a.name}
      year={a.year}
      cover={artworkUrl(a.id, 'album', 200)}
      artist={a.album_artist ? { name: a.album_artist.name, href: artistHref(a.album_artist.id), cover: artworkUrl(a.album_artist.id, 'artist', 24) } : undefined}
      loved={a.starred}
      facts={[['tracks', String(a.song_count)], ['length', length(a.duration_ms)], ['plays', String(a.play_count)]]}
      tracks={tracks.map(toTrackView)}
      playingId={playingId}
      onPlay={(i) => player.play(tracks, i)}
      onShuffle={() => player.shuffleAll(tracks)}
      actions={<AddToPlaylist trackIds={tracks.map((t) => t.id)}><Button><Plus />Add to…</Button></AddToPlaylist>}
    />
  )
}
