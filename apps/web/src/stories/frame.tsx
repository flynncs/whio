// shared bits for screen stories: the app chrome composed from parts, and the desktop/phone story pair.
import type { ReactNode } from 'react'
import type { StoryObj } from '@storybook/react-vite'
import { Ellipsis, House, Library, Pause, Repeat, Search, Shuffle, SkipBack, SkipForward, SlidersHorizontal, User } from 'lucide-react'
import { Artwork } from '@/components/ui/artwork'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/field'
import { Kbd } from '@/components/ui/kbd'
import { PaneAction, PaneLabel } from '@/components/ui/pane'
import {
  AlbumTheme, LyricGap, LyricLine, LyricSung, Lyrics, MiniPlayer, MiniPlayerArtist, MiniPlayerOpen, MiniPlayerProgress, MiniPlayerText,
  MiniPlayerTitle, Transport, TransportButton, TransportPlay, formatTime,
} from '@/components/ui/player'
import { SearchField } from '@/components/ui/search-field'
import {
  Avatar, MobileBody, MobileDock, MobileHeader, MobileHeaderTitle, MobileShell, Shell, Sidebar, SidebarFooter, SidebarGroup, SidebarGroupContent, SidebarItem, SidebarItemBadge, SidebarItemLabel, SidebarUser,
  SidebarUserName, TabBar, TabBarItem,
} from '@/components/ui/shell'
import { Slider, SliderTrack } from '@/components/ui/slider'
import { Brand } from '@/components/ui/splash'
import { StatusBar, StatusBarItem, StatusBarKey, StatusBarKeys } from '@/components/ui/status-bar'
import { DensityProvider, type Density } from '@/lib/density'
import { listenNav, lyrics, moss, playing, type NavGroup } from '../mocks/data'

export interface ScreenArgs { density: Density }

/** story pair: desktop at 1440×900, phone at 390×844 with touch density. */
export const desktop: StoryObj<ScreenArgs> = { args: { density: 'desktop' }, globals: { viewport: { value: 'desktop', isRotated: false } } }
export const phone: StoryObj<ScreenArgs> = { args: { density: 'touch' }, globals: { viewport: { value: 'phone', isRotated: false } } }

/** renders the desktop or the touch tree at the story's density. */
export function Screen({ density, desktop, touch }: { density: Density; desktop: ReactNode; touch: ReactNode }) {
  return <DensityProvider density={density}>{density === 'touch' ? touch : desktop}</DensityProvider>
}

export function AppSidebar({ groups, current, mini = true }: { groups: NavGroup[]; current: string; mini?: boolean }) {
  return (
    <Sidebar>
      <Brand />
      <SearchField aria-label="Search" trailing={<Kbd>/</Kbd>}><Input placeholder="Search" /></SearchField>
      {groups.map((g) => (
        <SidebarGroup key={g.label} aria-label={g.label}>
          <PaneLabel>{g.label}</PaneLabel>
          {g.action && <PaneAction>{g.action}</PaneAction>}
          <SidebarGroupContent>
            {g.links.map((l) => (
              <SidebarItem key={l.id} href={`#${l.id}`} aria-current={l.id === current ? 'page' : undefined}>
                {l.cover ? <Artwork src={l.cover} size={24} /> : l.icon && <l.icon />}
                <SidebarItemLabel>{l.label}</SidebarItemLabel>
                {l.badge !== undefined && <SidebarItemBadge data-tone={l.tone}>{l.badge}</SidebarItemBadge>}
              </SidebarItem>
            ))}
          </SidebarGroupContent>
        </SidebarGroup>
      ))}
      <SidebarFooter>
        {mini && (
          <AlbumTheme accent={moss.accent} wash={moss.wash}>
            <MiniPlayer variant="sidebar">
              <MiniPlayerOpen aria-label={`Open player: ${playing.track.title}`}>
                <Artwork src={playing.track.cover} size={40} />
                <MiniPlayerText><MiniPlayerTitle>{playing.track.title}</MiniPlayerTitle><MiniPlayerArtist>{playing.track.artist}</MiniPlayerArtist></MiniPlayerText>
              </MiniPlayerOpen>
              <Button size="icon-sm" aria-label="Pause" className="border-acc text-acc"><Pause className="fill-current" /></Button>
              <MiniPlayerProgress value={playing.state.position / playing.state.duration} />
            </MiniPlayer>
          </AlbumTheme>
        )}
        <SidebarUser>
          <Avatar>f</Avatar>
          <SidebarUserName>flynn</SidebarUserName>
          <SidebarItemBadge>admin</SidebarItemBadge>
          <Button size="icon-sm" variant="ghost" aria-label="Settings"><SlidersHorizontal /></Button>
        </SidebarUser>
      </SidebarFooter>
    </Sidebar>
  )
}

export function Dock() {
  const { track, state } = playing
  return (
    <AlbumTheme accent={moss.accent} wash={moss.wash}>
      <MiniPlayer>
        <MiniPlayerOpen aria-label={`Open player: ${track.title}`}>
          <Artwork src={track.cover} size={44} />
          <MiniPlayerText><MiniPlayerTitle>{track.title}</MiniPlayerTitle><MiniPlayerArtist>{track.artist} · {formatTime(state.position)}</MiniPlayerArtist></MiniPlayerText>
        </MiniPlayerOpen>
        <Button size="icon" variant="ghost" aria-label="Pause" className="text-acc"><Pause className="fill-current" /></Button>
        <MiniPlayerProgress value={state.position / state.duration} />
      </MiniPlayer>
    </AlbumTheme>
  )
}

const tabs = [
  { id: 'home', icon: House }, { id: 'library', icon: Library }, { id: 'search', icon: Search }, { id: 'you', icon: User },
] as const

export function AppTabBar({ current }: { current: (typeof tabs)[number]['id'] }) {
  return (
    <TabBar>
      {tabs.map((t) => <TabBarItem key={t.id} href={`#${t.id}`} aria-current={t.id === current ? 'page' : undefined}><t.icon />{t.id}</TabBarItem>)}
    </TabBar>
  )
}

export function AppStatus({ children }: { children: ReactNode }) {
  return (
    <StatusBar>
      <StatusBarItem>{children}</StatusBarItem>
      <StatusBarKeys>
        <StatusBarKey keys="/">search</StatusBarKey><StatusBarKey keys="space">play</StatusBarKey>
        <StatusBarKey keys="l">love</StatusBarKey><StatusBarKey keys="?">keys</StatusBarKey>
      </StatusBarKeys>
    </StatusBar>
  )
}

export function Seek({ format = 'flac 24/48' }: { format?: string }) {
  const { state } = playing
  return (
    <Slider aria-label="Seek" value={state.position} maxValue={state.duration}>
      <SliderTrack />
      <div className="flex items-center justify-between font-mono text-num text-fg3">
        <span>{formatTime(state.position)}</span><Badge>{format}</Badge><span>−{formatTime(state.duration - state.position)}</span>
      </div>
    </Slider>
  )
}

export function Controls() {
  return (
    <Transport>
      <TransportButton aria-label="Shuffle" data-on><Shuffle /></TransportButton>
      <TransportButton aria-label="Previous"><SkipBack /></TransportButton>
      <TransportPlay aria-label="Pause"><Pause /></TransportPlay>
      <TransportButton aria-label="Next"><SkipForward /></TransportButton>
      <TransportButton aria-label="Repeat"><Repeat /></TransportButton>
    </Transport>
  )
}

export function LyricLines({ current = 6 }: { current?: number }) {
  return (
    <Lyrics>
      {lyrics.map((l, i) => {
        if (!l.text) return <LyricGap key={i} />
        if (i !== current) {
          const away = Math.abs(i - current)
          return <LyricLine key={i} state={i < current ? 'past' : 'next'} style={{ opacity: Math.max(0.35, 1 - away * 0.15) }}>{l.text}</LyricLine>
        }
        return <LyricLine key={i} state="current"><LyricSung>Fat on the</LyricSung> miro, slow to move</LyricLine>
      })}
    </Lyrics>
  )
}

export const more = <Button size="icon" variant="ghost" aria-label="More"><Ellipsis /></Button>

/** a listen screen in the app chrome: sidebar and status bar on desktop, header, dock and tabs on touch. */
export function ListenFrame({ density, current, tab, title, children }: { density: Density; current: string; tab: 'home' | 'library' | 'search' | 'you'; title: string; children: ReactNode }) {
  return (
    <Screen
      density={density}
      desktop={
        <Shell>
          <AppSidebar groups={listenNav()} current={current} />
          {children}
          <AppStatus>scan idle · 41,208 tracks</AppStatus>
        </Shell>
      }
      touch={
        <MobileShell>
          <MobileHeader><MobileHeaderTitle>{title}</MobileHeaderTitle></MobileHeader>
          <MobileBody>{children}</MobileBody>
          <MobileDock><Dock /></MobileDock>
          <AppTabBar current={tab} />
        </MobileShell>
      }
    />
  )
}
