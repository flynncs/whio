import type { ReactNode } from 'react'
import { Outlet, createRootRoute, createRoute, createRouter } from '@tanstack/react-router'
import { FacadeAccounts, Sessions, Settings } from '@features/accounts'
import { Album, Artist, History, Home, Library, Search } from '@features/listen'
import { NowPlayingScreen, Queue } from '@features/player'
import { Mixes, Playlist, Playlists } from '@features/playlists'
import { Layout } from './Layout'
import { YouMenu } from './YouMenu'
import { SessionGate } from './session'

declare module '@tanstack/react-router' {
  interface Register { router: typeof router }
  interface StaticDataRouteOption { title?: string }
}

const root = createRootRoute({
  component: () => <SessionGate><Outlet /></SessionGate>,
})

const app = createRoute({ getParentRoute: () => root, id: 'app', component: Layout })

const screen = (path: string, title: string, component: () => ReactNode) =>
  createRoute({ getParentRoute: () => app, path, staticData: { title }, component })

const tree = root.addChildren([
  app.addChildren([
    screen('/', 'Home', Home),
    screen('library', 'Library', Library),
    screen('albums/$id', 'Album', Album),
    screen('artists/$id', 'Artist', Artist),
    screen('search', 'Search', Search),
    screen('queue', 'Queue', Queue),
    screen('history', 'History', History),
    screen('playlists', 'Playlists', Playlists),
    screen('playlists/$id', 'Playlist', Playlist),
    screen('mixes', 'Mixes', Mixes),
    screen('playing', 'Now playing', NowPlayingScreen),
    screen('you', 'You', YouMenu),
    screen('you/facades', 'Facade accounts', FacadeAccounts),
    screen('you/sessions', 'Sessions', Sessions),
    screen('you/settings', 'Settings', Settings),
  ]),
])

export const router = createRouter({ routeTree: tree, defaultPreload: 'intent' })
