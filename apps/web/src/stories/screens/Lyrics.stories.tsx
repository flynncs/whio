import type { Meta } from '@storybook/react-vite'
import { ChevronDown, Ellipsis, Heart, ListMusic, MonitorSpeaker } from 'lucide-react'
import { Artwork } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Columns, Page } from '@/components/ui/page'
import { Pane, PaneAction, PaneContent, PaneLabel } from '@/components/ui/pane'
import { AlbumTheme, NowPlayingArtist, NowPlayingHeader, NowPlayingTitle } from '@/components/ui/player'
import { MobileBody, MobileHeader, MobileHeaderBack, MobileHeaderTitle, MobileShell, Shell } from '@/components/ui/shell'
import { listenNav, moss, playing } from '../../mocks/data'
import { AppSidebar, AppStatus, Controls, LyricLines, Screen, Seek, desktop, phone, type ScreenArgs } from '../frame'

function Player({ density }: ScreenArgs) {
  const t = playing.track
  return (
    <AlbumTheme accent={moss.accent} wash={moss.wash}>
      <Screen
        density={density}
        desktop={
          <Shell>
            <AppSidebar groups={listenNav()} current="queue" mini={false} />
            <Page aria-label="Now playing">
              <Pane surface="wash" className="flex-1">
                <PaneLabel>lyrics · synced · lrclib</PaneLabel>
                <PaneAction>translate · t</PaneAction>
                <PaneContent className="px-10 py-8">
                  <Columns className="h-full grid-cols-[1fr_2fr]">
                    <div className="flex flex-col gap-4.5">
                      <Artwork src={t.cover} size="fill" lift />
                      <div><div className="text-h2 text-fg0">{t.title}</div><div className="text-small text-fg1">{t.artist} · {t.album}</div></div>
                      <Seek />
                      <Controls />
                      <div className="flex gap-2">
                        <Button size="sm" variant="ghost"><MonitorSpeaker />This device</Button>
                        <Button size="sm" variant="ghost"><ListMusic />Queue</Button>
                      </div>
                    </div>
                    <LyricLines />
                  </Columns>
                </PaneContent>
              </Pane>
            </Page>
            <AppStatus>lyrics · [ ] nudge timing · t translate · click a line to seek</AppStatus>
          </Shell>
        }
        touch={
          <MobileShell className="bg-wash">
            <MobileHeader>
              <MobileHeaderBack aria-label="Close"><ChevronDown /></MobileHeaderBack>
              <MobileHeaderTitle className="font-mono text-cap font-normal text-fg2">lyrics · synced</MobileHeaderTitle>
              <Button size="icon" variant="ghost" aria-label="More"><Ellipsis /></Button>
            </MobileHeader>
            <MobileBody className="px-6 py-2"><LyricLines /></MobileBody>
            <div className="flex flex-col gap-3 px-5 pt-3 pb-7">
              <NowPlayingHeader className="items-center">
                <NowPlayingTitle className="text-body font-normal">{t.title}</NowPlayingTitle>
                <NowPlayingArtist className="font-mono text-cap text-fg3">{t.artist}</NowPlayingArtist>
                <Button size="icon" variant="ghost" aria-label="Loved" className="text-love"><Heart className="fill-current" /></Button>
              </NowPlayingHeader>
              <Seek />
              <Controls />
            </div>
          </MobileShell>
        }
      />
    </AlbumTheme>
  )
}

const meta = { title: 'Screens/Listener/Lyrics', component: Player, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Player>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
