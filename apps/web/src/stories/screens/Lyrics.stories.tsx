import type { Meta } from '@storybook/react-vite'
import { AlbumTheme, AppShell, Artwork, Button, Columns, IconButton, Lyrics, MobileHeader, Page, Pane, Seek, Transport } from '@ui'
import { listenNav, lyrics, moss, playing } from '../../mocks/data'
import { desktop, phone, side, status, type ScreenArgs } from './frame'

function Player({ density }: ScreenArgs) {
  const t = playing.track
  const controls = (
    <>
      <Seek state={playing.state} format="flac 24/48" />
      <Transport state={playing.state} />
    </>
  )
  const lyr = <Lyrics lines={lyrics} current={5} progress={0.55} />
  const head = (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      <Artwork src={t.cover} size="fill" lift />
      <div><div className="w-h2">{t.title}</div><div className="w-small" style={{ color: 'var(--fg1)' }}>{t.artist} · {t.album}</div></div>
      {controls}
      <div style={{ display: 'flex', gap: 8 }}><Button size="sm" variant="ghost" icon="speaker">This device</Button><Button size="sm" variant="ghost" icon="queue">Queue</Button></div>
    </div>
  )
  return (
    <AlbumTheme theme={moss}>
      <AppShell density={density}
        sidebar={side(listenNav(), 'queue', false)}
        main={
          <Page label="Now playing">
            <Pane wash label="lyrics · synced · lrclib" action={{ label: 'translate · t' }} pad="32px 40px" className="w-grow">
              <Columns cols="1fr 2fr">{head}{lyr}</Columns>
            </Pane>
          </Page>
        }
        status={status('lyrics · [ ] nudge timing · t translate · click a line to seek')}
        touch={{
          tab: 'home', chrome: false, background: moss.wash,
          header: <MobileHeader back="down" title={<span className="w-cap">lyrics · synced</span>} actions={<IconButton icon="more" label="More" />} />,
          body: <div style={{ padding: '8px 24px' }}>{lyr}</div>,
          footer: <div style={{ padding: '12px 20px 28px', display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div style={{ display: 'flex', gap: 12, alignItems: 'center' }}><Artwork src={t.cover} size={44} /><div style={{ flex: 1 }}><div>{t.title}</div><div className="w-cap">{t.artist}</div></div><IconButton icon="heart" label="Loved" /></div>
            {controls}
          </div>,
        }}
      />
    </AlbumTheme>
  )
}

const meta = { title: 'Screens/Listener/Lyrics', component: Player, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Player>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
