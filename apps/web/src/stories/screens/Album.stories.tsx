import type { Meta } from '@storybook/react-vite'
import { AlbumTheme, AppShell, Button, Hero, IconButton, MobileHeader, NowPlaying, Page, Pane, TrackTable } from '@ui'
import { cover, listenNav, moss, mossbank, playing, upNext } from '../../mocks/data'
import { desktop, dock, phone, side, status, type ScreenArgs } from './frame'

function Album({ density }: ScreenArgs) {
  const hero = (
    <Hero cover={cover(3)} eyebrow="album · 2024" title="Mossbank" by="Pōkeka" byCover={cover(5)}
      facts={[['tracks', '9'], ['length', '38 min'], ['format', 'flac 24/48'], ['plays', '739']]}
      actions={<><Button variant="primary" icon="play">Play</Button><Button icon="shuffle">Shuffle</Button><IconButton icon="heart" label="Loved" variant="default" /><IconButton icon="more" label="More" variant="default" /></>} />
  )
  const tracks = <TrackTable tracks={mossbank} label="Mossbank" columns={['plays', 'heart']} playingId="t2" />
  return (
    <AlbumTheme theme={moss}>
      <AppShell density={density}
        sidebar={side(listenNav(), 'library', false)}
        main={<Page label="Mossbank" header={<Pane wash pad="24px">{hero}</Pane>}><Pane label="tracks">{tracks}</Pane></Page>}
        aside={<Pane as="aside" label="now playing" wash><NowPlaying {...playing} format="flac 24/48" upNext={upNext} upNextFrom="Mossbank" /></Pane>}
        status={status('playing · flac 24/48 → this device')}
        touch={{ tab: 'library', background: moss.wash, header: <MobileHeader back="back" actions={<IconButton icon="more" label="More" />} />, body: <>{hero}{tracks}</>, dock }}
      />
    </AlbumTheme>
  )
}

const meta = { title: 'Screens/Listener/Album', component: Album, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Album>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
