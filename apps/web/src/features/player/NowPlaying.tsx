import { useNavigate } from '@tanstack/react-router'
import { ListMusic, PanelRightClose } from 'lucide-react'
import { artistLine, artworkUrl, clock, type Track } from '@api/media'
import { Artwork } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Empty, EmptyDescription, EmptyIcon, EmptyTitle } from '@/components/ui/empty'
import { Item, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { Link } from '@/components/ui/link'
import { Page } from '@/components/ui/page'
import { Pane, PaneAction, PaneContent, PaneLabel } from '@/components/ui/pane'
import { NowPlaying, NowPlayingArtist, NowPlayingHeader, NowPlayingTitle, UpNext, UpNextHeader } from '@/components/ui/player'
import { currentTrack, usePlayer } from '@/player'
import { Controls, Seek, Volume } from './controls'
import { panel } from './panel'

function Header({ track }: { track: Track }) {
  return (
    <NowPlayingHeader className="grid-cols-1">
      <NowPlayingTitle>{track.title}</NowPlayingTitle>
      <NowPlayingArtist>
        {artistLine(track)}
        {track.album && <> · <Link href={`/albums/${track.album.id}`} className="hover:text-fg">{track.album.title}</Link></>}
      </NowPlayingArtist>
    </NowPlayingHeader>
  )
}

function Next({ limit }: { limit: number }) {
  const queue = usePlayer((s) => s.queue)
  const index = usePlayer((s) => s.index)
  const next = queue.slice(index + 1, index + 1 + limit)
  return (
    <UpNext>
      <UpNextHeader><span>up next{next.length ? '' : ' · nothing'}</span><Link href="/queue">queue →</Link></UpNextHeader>
      {next.map((t, i) => (
        <Item key={`${t.id}-${i}`}>
          <Artwork src={artworkUrl(t.id, 'track', 32)} size={32} />
          <ItemContent><ItemTitle>{t.title}</ItemTitle><ItemDescription>{artistLine(t)}</ItemDescription></ItemContent>
          <span className="font-mono text-num text-fg3">{clock(t.duration_ms)}</span>
        </Item>
      ))}
    </UpNext>
  )
}

function Nothing() {
  return (
    <Empty>
      <EmptyIcon><ListMusic /></EmptyIcon>
      <EmptyTitle>Nothing playing</EmptyTitle>
      <EmptyDescription>Play an album or a track and it shows up here.</EmptyDescription>
    </Empty>
  )
}

/** the desktop side pane. */
export function NowPlayingPanel() {
  const track = usePlayer(currentTrack)
  const error = usePlayer((s) => s.error)
  return (
    <Pane surface="wash" className="min-h-0 flex-1" aria-label="Now playing">
      <PaneLabel>now playing</PaneLabel>
      <PaneAction onPress={panel.close} aria-label="Hide player"><PanelRightClose className="size-3.5" /></PaneAction>
      <PaneContent className="min-h-0">
        {track ? (
          <NowPlaying>
            <Artwork src={artworkUrl(track.id, 'track', 320)} size="fill" lift />
            <Header track={track} />
            {error && <p className="text-small text-love">{error}</p>}
            <Seek />
            <Controls />
            <Volume />
            <Next limit={4} />
          </NowPlaying>
        ) : <Nothing />}
      </PaneContent>
    </Pane>
  )
}

/** the full screen player on touch. */
export function NowPlayingScreen() {
  const track = usePlayer(currentTrack)
  const error = usePlayer((s) => s.error)
  const navigate = useNavigate()
  return (
    <Page aria-label="Now playing">
      <Pane surface="wash" className="flex-1 touch:mx-4">
        <PaneContent>
          {track ? (
            <NowPlaying className="gap-5">
              <Artwork src={artworkUrl(track.id, 'track', 360)} size="fill" lift />
              <Header track={track} />
              {error && <p className="text-small text-love">{error}</p>}
              <Seek />
              <Controls />
              <Volume />
              <Button variant="ghost" onPress={() => void navigate({ href: '/queue' })}><ListMusic />Queue</Button>
            </NowPlaying>
          ) : <Nothing />}
        </PaneContent>
      </Pane>
    </Page>
  )
}

