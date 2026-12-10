import type { Meta } from '@storybook/react-vite'
import { Ellipsis, Plus } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { MixesView, PlaylistView, PlaylistsView } from '@features/playlists'
import { cover, lateDrives } from '../../mocks/data'
import { ListenFrame, desktop, phone, type ScreenArgs } from '../frame'

const tiles = (names: string[], sub: (i: number) => string, offset = 0) =>
  names.map((title, i) => ({ id: `${title}${i}`, title, sub: sub(i), cover: cover(((i + offset) % 8) + 1), href: '#playlist' }))

function Playlists({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="library" tab="library" title="Playlists">
      <PlaylistsView
        mine={tiles(['Late drives', 'Hut playlist', 'Gym', 'Sunday'], (i) => `${[64, 22, 41, 18][i]} tracks`)}
        following={tiles(['Daily Mix 1', 'Discover Weekly'], (i) => (i ? 'discover weekly · 30 tracks' : 'daily mix · 50 tracks'), 3)}
        others={tiles(['Ana picks'], () => '40 tracks · ana', 5)}
      />
    </ListenFrame>
  )
}

function Mixes({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="mixes" tab="library" title="Mixes">
      <MixesView
        kinds={[['all', 'all'], ['daily_mix', 'daily mixes'], ['discover_weekly', 'discover'], ['on_repeat', 'on repeat'], ['editorial_chart', 'charts']]}
        kind="all"
        onKind={() => {}}
        mixes={tiles(['Daily Mix 1', 'Daily Mix 2', 'Daily Mix 3', 'Discover Weekly', 'On repeat', 'Rainy sunday'], (i) => ['daily mix · 50 tracks · following', 'daily mix · 50 tracks', 'daily mix · 50 tracks', 'discover weekly · 30 tracks', 'on repeat · 25 tracks', 'prompt · 40 tracks · following'][i])}
      />
    </ListenFrame>
  )
}

function Playlist({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="late" tab="library" title="Playlist">
      <PlaylistView
        title="Late drives"
        eyebrow="playlist · yours"
        cover={cover(8)}
        facts={[['tracks', '9'], ['length', '41 min'], ['updated', 'today']]}
        tracks={lateDrives}
        playingId="p2"
        editable
        onReorder={() => {}}
        actions={<><Button><Plus />Add tracks</Button><Button size="icon" aria-label="More"><Ellipsis /></Button></>}
        selectionActions={() => <Button size="sm" variant="ghost"><Plus />Add to…</Button>}
      />
    </ListenFrame>
  )
}

function Mix({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="dm1" tab="library" title="Playlist">
      <PlaylistView
        title="Daily Mix 1"
        eyebrow="mix · daily mix · following"
        cover={cover(1)}
        facts={[['tracks', '8'], ['length', '35 min'], ['updated', '2 hours ago']]}
        tracks={lateDrives.slice(0, 8)}
        actions={<><Button aria-pressed>Following</Button><Button size="icon" aria-label="More"><Ellipsis /></Button></>}
      />
    </ListenFrame>
  )
}

function EmptyPlaylist({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="hut" tab="library" title="Playlist">
      <PlaylistView title="Hut playlist" eyebrow="playlist · yours" cover={cover(6)} facts={[['tracks', '0']]} tracks={[]} editable onAdd={() => {}} />
    </ListenFrame>
  )
}

const meta = { title: 'Screens/Listener/Playlists', component: Playlists, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Playlists>
export default meta
export const ListDesktop = { ...desktop }
export const ListPhone = { ...phone }
export const MixesDesktop = { ...desktop, render: Mixes }
export const MixesPhone = { ...phone, render: Mixes }
export const PlaylistDesktop = { ...desktop, render: Playlist }
export const PlaylistPhone = { ...phone, render: Playlist }
export const MixDesktop = { ...desktop, render: Mix }
export const EmptyDesktop = { ...desktop, render: EmptyPlaylist }
