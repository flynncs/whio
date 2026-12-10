import type { Meta } from '@storybook/react-vite'
import { SearchView } from '@features/listen'
import { albumTiles, artistTiles, lateDrives } from '../../mocks/data'
import { ListenFrame, desktop, phone, type ScreenArgs } from '../frame'

function Search({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="home" tab="search" title="Search">
      <SearchView
        query="kahu"
        onQuery={() => {}}
        tracks={lateDrives.slice(3, 8).map((t, i) => ({ ...t, source: i === 2 ? 'online' : 'disk' }))}
        albums={albumTiles.slice(4, 7)}
        artists={artistTiles.slice(0, 2)}
      />
    </ListenFrame>
  )
}

function Nothing({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="home" tab="search" title="Search">
      <SearchView query="zzz" onQuery={() => {}} tracks={[]} albums={[]} artists={[]} empty />
    </ListenFrame>
  )
}

const meta = { title: 'Screens/Listener/Search', component: Search, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Search>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
export const NothingFound = { ...desktop, render: Nothing }
