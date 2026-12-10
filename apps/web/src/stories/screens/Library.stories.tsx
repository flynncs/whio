import type { Meta } from '@storybook/react-vite'
import { LibraryAlbums, LibraryTracks, LibraryView, Tiles } from '@features/listen'
import { albumTiles, artistTiles, lateDrives } from '../../mocks/data'
import { ListenFrame, desktop, phone, type ScreenArgs } from '../frame'

const counts = { albums: 412, artists: 188, tracks: 41208 }

function Albums({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="library" tab="library" title="Library">
      <LibraryView tab="albums" order="recently_added" counts={counts} onTab={() => {}} onOrder={() => {}}>
        <LibraryAlbums albums={albumTiles} />
      </LibraryView>
    </ListenFrame>
  )
}

function Artists({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="library" tab="library" title="Library">
      <LibraryView tab="artists" order="name" counts={counts} onTab={() => {}} onOrder={() => {}}>
        <Tiles items={artistTiles} layout="wrap" />
      </LibraryView>
    </ListenFrame>
  )
}

function Tracks({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="library" tab="library" title="Library">
      <LibraryView tab="tracks" order="title" counts={counts} onTab={() => {}} onOrder={() => {}}>
        <LibraryTracks tracks={lateDrives} playingId="p1" />
      </LibraryView>
    </ListenFrame>
  )
}

const meta = { title: 'Screens/Listener/Library', component: Albums, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Albums>
export default meta
export const AlbumsDesktop = { ...desktop }
export const AlbumsPhone = { ...phone }
export const ArtistsDesktop = { ...desktop, render: Artists }
export const TracksDesktop = { ...desktop, render: Tracks }
export const TracksPhone = { ...phone, render: Tracks }
