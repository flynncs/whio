import { useEffect } from 'react'
import { Outlet, useLocation, useMatches, useRouter } from '@tanstack/react-router'
import { Mini, NowPlayingPanel, panel, usePanelOpen } from '@features/player'
import { SidebarPlaylists } from '@features/playlists'
import { currentTrack, player, usePlayer } from '@/player'
import { RouterProvider } from '@/components/ui/link'
import { ChevronLeft, Search } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/field'
import { Kbd } from '@/components/ui/kbd'
import { PaneLabel } from '@/components/ui/pane'
import { SearchField } from '@/components/ui/search-field'
import {
  Avatar, MobileBody, MobileDock, MobileHeader, MobileHeaderBack, MobileHeaderTitle, MobileShell, Shell, ShellAside, Sidebar, SidebarFooter, SidebarGroup,
  SidebarGroupContent, SidebarItem, SidebarItemBadge, SidebarItemLabel, SidebarUser, SidebarUserName, TabBar, TabBarItem,
} from '@/components/ui/shell'
import { Brand } from '@/components/ui/splash'
import { DensityProvider, useDensity } from '@/lib/density'
import { currentLink, navFor, tabFor, tabs } from './nav'
import { useMe } from './session'

/** the signed-in app chrome. pages render their own Page; on touch the title moves to the mobile header. */
export function Layout() {
  const router = useRouter()
  const touch = useDensity() === 'touch'
  useEffect(() => {
    void player.restore()
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement
      if (e.key !== ' ' || e.repeat || el.closest('input, textarea, select, button, a, [role=slider], [role=row], [role=option], [role=gridcell], [contenteditable]')) return
      e.preventDefault()
      player.toggle()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  return (
    <RouterProvider navigate={(href) => router.navigate({ href })}>
      <DensityProvider>{touch ? <TouchLayout /> : <DesktopLayout />}</DensityProvider>
    </RouterProvider>
  )
}

function DesktopLayout() {
  const me = useMe()
  const path = useLocation({ select: (l) => l.pathname })
  const groups = navFor(me)
  const current = currentLink(groups, path)
  const router = useRouter()
  const playing = usePlayer((s) => !!currentTrack(s))
  const pane = usePanelOpen() && playing
  return (
    <Shell>
      <Sidebar>
        <Brand />
        <SearchField aria-label="Search" trailing={<Kbd>/</Kbd>} onSubmit={(q) => router.navigate({ href: `/search?q=${encodeURIComponent(q)}` })}>
          <Input placeholder="Search" />
        </SearchField>
        {groups.map((g, i) => [
          <SidebarGroup key={g.label} aria-label={g.label}>
            <PaneLabel>{g.label}</PaneLabel>
            <SidebarGroupContent>
              {g.links.map((l) => (
                <SidebarItem key={l.href} href={l.href} aria-current={l.href === current ? 'page' : undefined}>
                  <l.icon /><SidebarItemLabel>{l.label}</SidebarItemLabel>
                </SidebarItem>
              ))}
            </SidebarGroupContent>
          </SidebarGroup>,
          i === 0 && <SidebarPlaylists key="playlists" path={path} />,
        ])}
        <SidebarFooter>
          {!pane && <Mini variant="sidebar" onOpen={panel.open} />}
          <SidebarUser>
            <Avatar>{(me.display_name || me.username)[0]}</Avatar>
            <SidebarUserName>{me.display_name || me.username}</SidebarUserName>
            {me.role === 'admin' && <SidebarItemBadge>admin</SidebarItemBadge>}
          </SidebarUser>
        </SidebarFooter>
      </Sidebar>
      <Outlet />
      {pane && <ShellAside><NowPlayingPanel /></ShellAside>}
    </Shell>
  )
}

function TouchLayout() {
  const router = useRouter()
  const path = useLocation({ select: (l) => l.pathname })
  const matches = useMatches()
  const title = [...matches].reverse().find((m) => m.staticData?.title)?.staticData?.title
  const nested = path.split('/').filter(Boolean).length > 1
  const tab = tabFor(path)
  const playing = usePlayer((s) => !!currentTrack(s))
  return (
    <MobileShell>
      <MobileHeader>
        {nested && <MobileHeaderBack aria-label="Back"><ChevronLeft /></MobileHeaderBack>}
        <MobileHeaderTitle>{title}</MobileHeaderTitle>
        <Button size="icon" variant="ghost" aria-label="Search" onPress={() => router.navigate({ href: '/search' })}><Search /></Button>
      </MobileHeader>
      <MobileBody><Outlet /></MobileBody>
      {playing && path !== '/playing' && <MobileDock><Mini variant="dock" onOpen={() => router.navigate({ href: '/playing' })} /></MobileDock>}
      <TabBar>
        {tabs.map((t) => <TabBarItem key={t.href} href={t.href} aria-current={t.href === tab ? 'page' : undefined}><t.icon />{t.label}</TabBarItem>)}
      </TabBar>
    </MobileShell>
  )
}
