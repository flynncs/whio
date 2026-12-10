import { Outlet, useLocation, useMatches, useRouter } from '@tanstack/react-router'
import { AppShell, IconButton, LinkProvider, MobileHeader, Sidebar } from '@ui'
import { currentLink, navFor, tabFor } from './nav'
import { useMe } from './session'

/** the signed-in app chrome. pages render their own Page + PageHeader; on touch the title moves to the mobile header. */
export function Layout() {
  const me = useMe()
  const router = useRouter()
  const path = useLocation({ select: (l) => l.pathname })
  const matches = useMatches()
  const title = [...matches].reverse().find((m) => m.staticData?.title)?.staticData?.title
  const nested = path.split('/').filter(Boolean).length > 1
  const groups = navFor(me)
  return (
    <LinkProvider navigate={(href) => router.navigate({ href })}>
      <AppShell
        sidebar={<Sidebar groups={groups} current={currentLink(groups, path)} user={{ name: me.display_name || me.username, role: me.role === 'admin' ? 'admin' : undefined }} />}
        main={<Outlet />}
        touch={{
          tab: tabFor(path),
          header: <MobileHeader back={nested ? 'back' : undefined} title={title} actions={<IconButton icon="search" label="Search" onPress={() => router.navigate({ href: '/search' })} />} />,
          body: <Outlet />,
        }}
      />
    </LinkProvider>
  )
}
