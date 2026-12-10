import { useNavigate } from '@tanstack/react-router'
import { Disc3 } from 'lucide-react'
import { useMe } from '@app/session'
import { Columns, Page, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneAction, PaneContent, PaneLabel } from '@/components/ui/pane'
import { relativeTime } from '@/lib/format'
import type { RowView, TileView } from '@/lib/types'
import { player } from '@/player'
import { useAlbums, useHistory, useTracks } from './api'
import { usePlayFrom } from './actions'
import { albumTile, trackRow } from './map'
import { Nothing, Rows, Tiles } from './parts'

export interface HomeViewProps {
  greeting: string
  summary?: string
  jumpBackIn: TileView[]
  recentlyAdded: TileView[]
  onRepeat: RowView[]
  lately: RowView[]
  onPlayAlbum?: (id: string) => void
  onPlayTrack?: (id: string) => void
  onSeeAll?: (what: 'albums' | 'history') => void
}

/** the home screen, from view models. */
export function HomeView({ greeting, summary, jumpBackIn, recentlyAdded, onRepeat, lately, onPlayAlbum, onPlayTrack, onSeeAll }: HomeViewProps) {
  const empty = !jumpBackIn.length && !recentlyAdded.length
  return (
    <Page aria-label="Home">
      <PageHeader>
        <PageHeading><PageTitle>{greeting}</PageTitle>{summary && <PageDescription>{summary}</PageDescription>}</PageHeading>
      </PageHeader>
      <PageBody>
        {empty && (
          <Pane><PaneContent><Nothing icon={<Disc3 />} title="Nothing here yet">Scan a library or play something from an app, and it shows up here.</Nothing></PaneContent></Pane>
        )}
        {jumpBackIn.length > 0 && (
          <Pane>
            <PaneLabel>jump back in</PaneLabel>
            <PaneContent><Tiles items={jumpBackIn} onPlay={onPlayAlbum} className="grid-cols-6" /></PaneContent>
          </Pane>
        )}
        {recentlyAdded.length > 0 && (
          <Pane>
            <PaneLabel>recently added</PaneLabel>
            <PaneAction onPress={() => onSeeAll?.('albums')}>see all</PaneAction>
            <PaneContent><Tiles items={recentlyAdded} onPlay={onPlayAlbum} className="grid-cols-6" /></PaneContent>
          </Pane>
        )}
        {(onRepeat.length > 0 || lately.length > 0) && (
          <Columns>
            <Pane>
              <PaneLabel>most played</PaneLabel>
              <PaneContent><Rows items={onRepeat} onPlay={onPlayTrack} /></PaneContent>
            </Pane>
            <Pane>
              <PaneLabel>lately</PaneLabel>
              <PaneAction onPress={() => onSeeAll?.('history')}>history</PaneAction>
              <PaneContent><Rows items={lately} onPlay={onPlayTrack} /></PaneContent>
            </Pane>
          </Columns>
        )}
      </PageBody>
    </Page>
  )
}

function greet(name: string, hour = new Date().getHours()) {
  const part = hour < 5 ? 'Late night' : hour < 12 ? 'Morning' : hour < 18 ? 'Afternoon' : 'Evening'
  return `${part}, ${name}`
}

export function Home() {
  const me = useMe()
  const navigate = useNavigate()
  const played = useAlbums({ order: 'play_date', direction: 'desc', recently_played: true, limit: 6 })
  const added = useAlbums({ order: 'recently_added', limit: 6 })
  const top = useTracks({ order: 'play_count', direction: 'desc', limit: 5 })
  const all = useTracks({ limit: 1 })
  const history = useHistory()
  const playFrom = usePlayFrom()
  const topTracks = top.data?.items.filter((t) => t.play_count > 0) ?? []
  const listens = (history.data?.pages[0]?.items ?? []).filter((l) => l.track).slice(0, 5)
  const tracksById = new Map([...topTracks, ...listens.map((l) => l.track!)].map((t) => [t.id, t]))
  return (
    <HomeView
      greeting={greet(me.display_name || me.username)}
      summary={all.data ? `${all.data.total.toLocaleString()} tracks` : undefined}
      jumpBackIn={played.data?.items.map((a) => albumTile(a)) ?? []}
      recentlyAdded={added.data?.items.map((a) => albumTile(a)) ?? []}
      onRepeat={topTracks.map((t) => trackRow(t, `${t.play_count}×`))}
      lately={listens.map((l) => trackRow(l.track!, relativeTime(l.listen_at)))}
      onPlayAlbum={(id) => void playFrom.album(id)}
      onPlayTrack={(id) => { const t = tracksById.get(id); if (t) player.play([t]) }}
      onSeeAll={(what) => void navigate({ href: what === 'albums' ? '/library?tab=albums&order=recently_added' : '/history' })}
    />
  )
}
