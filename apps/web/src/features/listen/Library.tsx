import type { ReactNode } from 'react'
import { useLocation, useNavigate } from '@tanstack/react-router'
import { Disc3 } from 'lucide-react'
import { toTrackView, type Track } from '@api/media'
import { TrackTable } from '@/components/track-table'
import { Page, PageActions, PageBody, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Link } from '@/components/ui/link'
import { Pane, PaneContent } from '@/components/ui/pane'
import { Select, SelectItem, SelectList, SelectPopover, SelectTrigger } from '@/components/ui/select'
import { Tab, TabCount, TabList, TabPanel, Tabs } from '@/components/ui/tabs'
import type { TileView, TrackView } from '@/lib/types'
import { currentTrack, player, usePlayer } from '@/player'
import { useAlbumPages, useArtistPages, useTrackPages, type AlbumQuery, type ArtistQuery, type TrackQuery } from './api'
import { usePlayFrom } from './actions'
import { albumTile, artistTile } from './map'
import { Failed, LoadMore, Nothing, Tiles } from './parts'

export type LibraryTab = 'albums' | 'artists' | 'tracks'

const orders: Record<LibraryTab, Array<[string, string]>> = {
  albums: [['name', 'Name'], ['recently_added', 'Recently added'], ['play_count', 'Most played'], ['play_date', 'Recently played'], ['max_year', 'Year']],
  artists: [['name', 'Name'], ['play_count', 'Most played'], ['album_count', 'Most albums']],
  tracks: [['title', 'Title'], ['artist', 'Artist'], ['recently_added', 'Recently added'], ['play_count', 'Most played']],
}

/** orders that read best biggest first */
const descending = new Set(['recently_added', 'play_count', 'play_date', 'max_year', 'album_count'])

export interface LibraryViewProps {
  tab: LibraryTab
  order: string
  counts: Partial<Record<LibraryTab, number>>
  onTab: (tab: LibraryTab) => void
  onOrder: (order: string) => void
  /** the open tab's contents */
  children: ReactNode
}

export function LibraryView({ tab, order, counts, onTab, onOrder, children }: LibraryViewProps) {
  return (
    <Page aria-label="Library">
      <PageHeader>
        <PageHeading><PageTitle>Library</PageTitle></PageHeading>
        <PageActions>
          <Select aria-label="Sort by" selectedKey={order} onSelectionChange={(k) => onOrder(String(k))} className="w-44">
            <SelectTrigger />
            <SelectPopover>
              <SelectList>{orders[tab].map(([id, label]) => <SelectItem key={id} id={id}>{label}</SelectItem>)}</SelectList>
            </SelectPopover>
          </Select>
        </PageActions>
      </PageHeader>
      <PageBody>
        <nav aria-label="More of your library" className="hidden gap-2 overflow-x-auto px-4 [scrollbar-width:none] touch:flex">
          {[['/playlists', 'Playlists'], ['/mixes', 'Mixes'], ['/queue', 'Queue'], ['/history', 'History']].map(([href, label]) => (
            <Link key={href} href={href} className="flex h-ctl-md flex-none items-center rounded-ui border border-line2 px-3.5 text-fg">{label}</Link>
          ))}
        </nav>
        <Tabs selectedKey={tab} onSelectionChange={(k) => onTab(k as LibraryTab)}>
          <TabList aria-label="Library" className="touch:mx-4">
            {(['albums', 'artists', 'tracks'] as const).map((t) => (
              <Tab key={t} id={t}>{t}{counts[t] != null && <TabCount>{counts[t]!.toLocaleString()}</TabCount>}</Tab>
            ))}
          </TabList>
          <TabPanel id={tab} className="pt-4">{children}</TabPanel>
        </Tabs>
      </PageBody>
    </Page>
  )
}

export function LibraryAlbums({ albums, onPlay }: { albums: TileView[]; onPlay?: (id: string) => void }) {
  if (!albums.length) return <Nothing icon={<Disc3 />} title="No albums yet">Albums you play, love or own show up here.</Nothing>
  return <Tiles items={albums} layout="wrap" onPlay={onPlay} />
}

export function LibraryTracks({ tracks, playingId, onPlay }: { tracks: TrackView[]; playingId?: string; onPlay?: (index: number) => void }) {
  if (!tracks.length) return <Nothing icon={<Disc3 />} title="No tracks yet" />
  return (
    <Pane>
      <PaneContent>
        <TrackTable tracks={tracks} art columns={['album', 'plays', 'heart']} aria-label="Tracks" playingId={playingId} onPlay={(id) => onPlay?.(tracks.findIndex((t) => t.id === id))} />
      </PaneContent>
    </Pane>
  )
}

const pick = (search: Record<string, unknown>) => {
  const tab: LibraryTab = search.tab === 'artists' || search.tab === 'tracks' ? search.tab : 'albums'
  const order = typeof search.order === 'string' && orders[tab].some(([o]) => o === search.order) ? search.order : orders[tab][0][0]
  return { tab, order }
}

const direction = (order: string) => (descending.has(order) ? 'desc' : 'asc') as 'asc' | 'desc'

export function Library() {
  const search = useLocation({ select: (l) => l.search as Record<string, unknown> })
  const navigate = useNavigate()
  const { tab, order } = pick(search)
  const go = (next: { tab?: LibraryTab; order?: string }) =>
    void navigate({ href: `/library?${new URLSearchParams({ tab: next.tab ?? tab, ...(next.order && { order: next.order }) })}` })
  const albums = useAlbumPages({ order: (tab === 'albums' ? order : 'name') as AlbumQuery['order'], direction: tab === 'albums' ? direction(order) : 'asc' }, tab === 'albums')
  const artists = useArtistPages({ order: (tab === 'artists' ? order : 'name') as ArtistQuery['order'], direction: tab === 'artists' ? direction(order) : 'asc' }, tab === 'artists')
  const tracks = useTrackPages({ order: (tab === 'tracks' ? order : 'title') as TrackQuery['order'], direction: tab === 'tracks' ? direction(order) : 'asc' }, tab === 'tracks')
  const playingId = usePlayer((s) => currentTrack(s)?.id)
  const playFrom = usePlayFrom()
  const open = { albums, artists, tracks }[tab]
  const loadedTracks: Track[] = tracks.data?.pages.flatMap((p) => p.items) ?? []
  return (
    <LibraryView
      tab={tab}
      order={order}
      counts={{ albums: albums.data?.pages[0]?.total, artists: artists.data?.pages[0]?.total, tracks: tracks.data?.pages[0]?.total }}
      onTab={(t) => go({ tab: t })}
      onOrder={(o) => go({ order: o })}
    >
      {open.error ? <Failed error={open.error} /> : open.data && (
        <>
          {tab === 'albums' && <LibraryAlbums albums={albums.data!.pages.flatMap((p) => p.items).map((a) => albumTile(a))} onPlay={(id) => void playFrom.album(id)} />}
          {tab === 'artists' && (
            <Tiles items={artists.data!.pages.flatMap((p) => p.items).map(artistTile)} layout="wrap" onPlay={(id) => void playFrom.artist(id)} />
          )}
          {tab === 'tracks' && <LibraryTracks tracks={loadedTracks.map(toTrackView)} playingId={playingId} onPlay={(i) => player.play(loadedTracks, i)} />}
          <LoadMore more={!!open.hasNextPage} loading={open.isFetchingNextPage} onMore={() => void open.fetchNextPage()} />
        </>
      )}
    </LibraryView>
  )
}
