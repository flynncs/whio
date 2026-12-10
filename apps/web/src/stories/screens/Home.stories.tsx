import type { Meta } from '@storybook/react-vite'
import { Clock, Play } from 'lucide-react'
import { Artwork } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Card, CardDescription, CardGrid, CardMedia, CardPlay, CardTitle } from '@/components/ui/card'
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Link } from '@/components/ui/link'
import { Columns, Page, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneAction, PaneContent, PaneLabel } from '@/components/ui/pane'
import { MobileBody, MobileDock, MobileHeader, MobileHeaderTitle, MobileShell, Shell } from '@/components/ui/shell'
import { cover, listenNav } from '../../mocks/data'
import { AppSidebar, AppStatus, AppTabBar, Dock, Screen, desktop, phone, type ScreenArgs } from '../frame'

const albums = ['Mossbank', 'Kaitiaki', 'Hui', 'Ridge', 'Kahu', 'Greywater', 'Low tide', 'Saddle']
const artists = ['Pōkeka', 'Tarn & Scree', 'Ana Kerei', 'Low Saddle', 'Pōkeka', 'Ana Kerei', 'The Totara Set', 'Low Saddle']
const mixes = ['Daily Mix 1', 'Daily Mix 2', 'Discover Weekly', 'On repeat', 'Rediscover', 'Release radar']

function Tiles({ items }: { items: Array<{ title: string; sub: string; n: number }> }) {
  return (
    <CardGrid className="grid-cols-6">
      {items.map((a) => (
        <Card key={a.title}>
          <CardMedia>
            <Link href="#" aria-label={a.title}><Artwork src={cover(a.n)} size="fill" /></Link>
            <CardPlay aria-label={`Play ${a.title}`}><Play /></CardPlay>
          </CardMedia>
          <CardTitle><Link href="#">{a.title}</Link></CardTitle>
          <CardDescription>{a.sub}</CardDescription>
        </Card>
      ))}
    </CardGrid>
  )
}

function Body() {
  return (
    <>
      <Pane>
        <PaneLabel>jump back in</PaneLabel>
        <PaneContent><Tiles items={albums.slice(0, 6).map((a, i) => ({ title: a, sub: artists[i], n: i + 1 }))} /></PaneContent>
      </Pane>
      <Pane>
        <PaneLabel>made for you</PaneLabel>
        <PaneContent><Tiles items={mixes.map((m, i) => ({ title: m, sub: 'mix · 50 tracks', n: ((i + 3) % 8) + 1 }))} /></PaneContent>
      </Pane>
      <Columns>
        <Pane>
          <PaneLabel>recently added</PaneLabel>
          <PaneAction>see all</PaneAction>
          <PaneContent>
            {albums.slice(2, 7).map((a, i) => (
              <Item key={a}>
                <ItemMedia><Artwork src={cover(i + 3)} /></ItemMedia>
                <ItemContent><ItemTitle>{a}</ItemTitle><ItemDescription>{artists[i + 2]} · album</ItemDescription></ItemContent>
                <ItemActions className="font-mono text-cap text-fg3">{i + 1}d</ItemActions>
              </Item>
            ))}
          </PaneContent>
        </Pane>
        <Pane>
          <PaneLabel>on repeat this week</PaneLabel>
          <PaneContent>
            {['Kererū', 'Night rivers', 'Ridge', 'Hui', 'Kahu'].map((t, i) => (
              <Item key={t}>
                <ItemMedia><Artwork src={cover(((i * 3) % 8) + 1)} /></ItemMedia>
                <ItemContent><ItemTitle>{t}</ItemTitle><ItemDescription>{artists[i]}</ItemDescription></ItemContent>
                <ItemActions className="font-mono text-num text-fg3">{40 - i * 6}×</ItemActions>
              </Item>
            ))}
          </PaneContent>
        </Pane>
      </Columns>
    </>
  )
}

function Home({ density }: ScreenArgs) {
  return (
    <Screen
      density={density}
      desktop={
        <Shell>
          <AppSidebar groups={listenNav()} current="home" />
          <Page aria-label="Home">
            <PageHeader>
              <PageHeading><PageTitle>Evening, flynn</PageTitle><PageDescription>41,208 tracks · 3 new albums since yesterday</PageDescription></PageHeading>
            </PageHeader>
            <PageBody><Body /></PageBody>
          </Page>
          <AppStatus>scan idle · 41,208 tracks</AppStatus>
        </Shell>
      }
      touch={
        <MobileShell>
          <MobileHeader>
            <MobileHeaderTitle>Evening, flynn</MobileHeaderTitle>
            <Button size="icon" variant="ghost" aria-label="History"><Clock /></Button>
          </MobileHeader>
          <MobileBody><Body /></MobileBody>
          <MobileDock><Dock /></MobileDock>
          <AppTabBar current="home" />
        </MobileShell>
      }
    />
  )
}

const meta = { title: 'Screens/Listener/Home', component: Home, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Home>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
