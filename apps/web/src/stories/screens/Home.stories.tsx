import type { Meta } from '@storybook/react-vite'
import { AlbumCard, AppShell, CardRow, Columns, IconButton, MediaRow, MobileHeader, Page, PageHeader, Pane } from '@ui'
import { cover, listenNav } from '../../mocks/data'
import { desktop, dock, phone, side, status, type ScreenArgs } from './frame'

const albums = ['Mossbank', 'Kaitiaki', 'Hui', 'Ridge', 'Kahu', 'Greywater', 'Low tide', 'Saddle']
const artists = ['Pōkeka', 'Tarn & Scree', 'Ana Kerei', 'Low Saddle', 'Pōkeka', 'Ana Kerei', 'The Totara Set', 'Low Saddle']

function Home({ density }: ScreenArgs) {
  const body = (
    <>
      <Pane label="jump back in" padTouch="14px 0 0">
        <CardRow cols={6}>{albums.slice(0, 6).map((a, i) => <AlbumCard key={a} cover={cover(i + 1)} title={a} subtitle={artists[i]} onPlay={() => {}} />)}</CardRow>
      </Pane>
      <Pane label="made for you" padTouch="14px 0 0">
        <CardRow cols={6}>
          {['Daily Mix 1', 'Daily Mix 2', 'Discover Weekly', 'On repeat', 'Rediscover', 'Release radar'].map((m, i) => <AlbumCard key={m} cover={cover(((i + 3) % 8) + 1)} title={m} subtitle="mix · 50 tracks" onPlay={() => {}} />)}
        </CardRow>
      </Pane>
      <Columns cols="1fr 1fr">
        <Pane label="recently added" action={{ label: 'see all' }}>
          {albums.slice(2, 7).map((a, i) => <MediaRow key={a} cover={cover(i + 3)} title={a} subtitle={`${artists[i + 2]} · album`} trailing={<span className="w-cap">{i + 1}d</span>} />)}
        </Pane>
        <Pane label="on repeat this week">
          {['Kererū', 'Night rivers', 'Ridge', 'Hui', 'Kahu'].map((t, i) => <MediaRow key={t} cover={cover(((i * 3) % 8) + 1)} title={t} subtitle={artists[i]} trailing={<span className="w-num">{40 - i * 6}×</span>} />)}
        </Pane>
      </Columns>
    </>
  )
  return (
    <AppShell density={density}
      sidebar={side(listenNav(), 'home')}
      main={<Page label="Home" header={<PageHeader title="Evening, flynn" description="41,208 tracks · 3 new albums since yesterday" />}>{body}</Page>}
      status={status('scan idle · 41,208 tracks')}
      touch={{ tab: 'home', header: <MobileHeader title="Evening, flynn" actions={<IconButton icon="history" label="History" />} />, body, dock }}
    />
  )
}

const meta = { title: 'Screens/Listener/Home', component: Home, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Home>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
