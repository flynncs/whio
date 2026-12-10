import type { Meta } from '@storybook/react-vite'
import { ChevronLeft, Ellipsis, Heart, MonitorSpeaker, Play, Shuffle, Volume2 } from 'lucide-react'
import { TrackTable } from '@/components/track-table'
import { Artwork } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Fact, FactLabel, FactValue, Facts } from '@/components/ui/facts'
import { Hero, HeroActions, HeroArt, HeroByline, HeroContent, HeroEyebrow, HeroTitle } from '@/components/ui/hero'
import { Link } from '@/components/ui/link'
import { Page, PageBody } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import { AlbumTheme, NowPlaying, NowPlayingArtist, NowPlayingHeader, NowPlayingTitle, NowPlayingVolume, UpNext, UpNextHeader } from '@/components/ui/player'
import { Slider, SliderTrack } from '@/components/ui/slider'
import { Item, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { MobileBody, MobileDock, MobileHeader, MobileHeaderBack, MobileShell, Shell, ShellAside } from '@/components/ui/shell'
import { cover, listenNav, moss, mossbank, playing, upNext } from '../../mocks/data'
import { AppSidebar, AppStatus, AppTabBar, Controls, Dock, Screen, Seek, desktop, phone, type ScreenArgs } from '../frame'

function AlbumHero() {
  return (
    <Hero>
      <HeroArt><Artwork src={cover(3)} size={200} lift alt="Cover of Mossbank" /></HeroArt>
      <HeroContent>
        <HeroEyebrow>album · 2024</HeroEyebrow>
        <HeroTitle>Mossbank</HeroTitle>
        <HeroByline><Artwork src={cover(5)} size={24} shape="round" /><Link href="#">Pōkeka</Link></HeroByline>
        <HeroActions>
          <Button variant="primary"><Play className="fill-current" />Play</Button>
          <Button><Shuffle />Shuffle</Button>
          <Button size="icon" aria-label="Loved" className="text-love"><Heart className="fill-current" /></Button>
          <Button size="icon" aria-label="More"><Ellipsis /></Button>
        </HeroActions>
      </HeroContent>
      <Facts>
        {[['tracks', '9'], ['length', '38 min'], ['format', 'flac 24/48'], ['plays', '739']].map(([k, v]) => <Fact key={k}><FactLabel>{k}</FactLabel><FactValue>{v}</FactValue></Fact>)}
      </Facts>
    </Hero>
  )
}

const tracks = <TrackTable tracks={mossbank} aria-label="Mossbank" playingId="t2" />

function Album({ density }: ScreenArgs) {
  const { track } = playing
  return (
    <AlbumTheme accent={moss.accent} wash={moss.wash}>
      <Screen
        density={density}
        desktop={
          <Shell>
            <AppSidebar groups={listenNav()} current="library" mini={false} />
            <Page aria-label="Mossbank">
              <Pane surface="wash" className="flex-none"><AlbumHero /></Pane>
              <PageBody>
                <Pane><PaneLabel>tracks</PaneLabel><PaneContent>{tracks}</PaneContent></Pane>
              </PageBody>
            </Page>
            <ShellAside>
              <Pane surface="wash" className="min-h-0 flex-1" aria-label="Now playing">
                <PaneLabel>now playing</PaneLabel>
                <PaneContent className="min-h-0">
                  <NowPlaying>
                    <Artwork src={track.cover} size="fill" lift />
                    <NowPlayingHeader>
                      <NowPlayingTitle>{track.title}</NowPlayingTitle>
                      <NowPlayingArtist>{track.artist} · {track.album}</NowPlayingArtist>
                      <Button size="icon-sm" variant="ghost" aria-label="Loved" className="text-love"><Heart className="fill-current" /></Button>
                    </NowPlayingHeader>
                    <Seek />
                    <Controls />
                    <NowPlayingVolume>
                      <Volume2 />
                      <Slider aria-label="Volume" defaultValue={70} data-tone="neutral"><SliderTrack /></Slider>
                      <Button size="sm" variant="ghost"><MonitorSpeaker />This device</Button>
                    </NowPlayingVolume>
                    <UpNext>
                      <UpNextHeader><span>up next · from Mossbank</span><Link href="#">queue →</Link></UpNextHeader>
                      {upNext.map((t) => (
                        <Item key={t.id}>
                          <Artwork src={t.cover} size={32} />
                          <ItemContent><ItemTitle>{t.title}</ItemTitle><ItemDescription>{t.artist}</ItemDescription></ItemContent>
                          <span className="font-mono text-num text-fg3">{t.duration}</span>
                        </Item>
                      ))}
                    </UpNext>
                  </NowPlaying>
                </PaneContent>
              </Pane>
            </ShellAside>
            <AppStatus>playing · flac 24/48 → this device</AppStatus>
          </Shell>
        }
        touch={
          <MobileShell className="bg-wash">
            <MobileHeader>
              <MobileHeaderBack aria-label="Back"><ChevronLeft /></MobileHeaderBack>
              <span className="flex-1" />
              <Button size="icon" variant="ghost" aria-label="More"><Ellipsis /></Button>
            </MobileHeader>
            <MobileBody><AlbumHero />{tracks}</MobileBody>
            <MobileDock><Dock /></MobileDock>
            <AppTabBar current="library" />
          </MobileShell>
        }
      />
    </AlbumTheme>
  )
}

const meta = { title: 'Screens/Listener/Album', component: Album, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Album>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
