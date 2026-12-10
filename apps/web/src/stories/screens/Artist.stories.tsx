import type { Meta } from '@storybook/react-vite'
import { ArtistView } from '@features/listen'
import { albumTiles, cover, lateDrives } from '../../mocks/data'
import { ListenFrame, desktop, phone, type ScreenArgs } from '../frame'

function Artist({ density }: ScreenArgs) {
  return (
    <ListenFrame density={density} current="library" tab="library" title="Artist">
      <ArtistView
        name="Pōkeka"
        cover={cover(5)}
        facts={[['albums', '5'], ['tracks', '48'], ['plays', '1,204']]}
        top={lateDrives.slice(0, 5).map((t, i) => ({ ...t, plays: 200 - i * 30 }))}
        albums={albumTiles.slice(0, 5).map((a, i) => ({ ...a, sub: String(2024 - i) }))}
        playingId="p1"
      />
    </ListenFrame>
  )
}

const meta = { title: 'Screens/Listener/Artist', component: Artist, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Artist>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
