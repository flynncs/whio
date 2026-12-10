import { Outlet, createRootRoute, createRoute, createRouter, redirect } from '@tanstack/react-router'
import { Layout } from './Layout'
import { Placeholder } from './Placeholder'
import { SessionGate } from './session'
import { queryClient } from './query'
import { meQuery } from './session'

declare module '@tanstack/react-router' {
  interface Register { router: typeof router }
  interface StaticDataRouteOption { title?: string }
}

const root = createRootRoute({
  component: () => <SessionGate><Outlet /></SessionGate>,
})

const app = createRoute({ getParentRoute: () => root, id: 'app', component: Layout })

const page = (path: string, title: string, step: string) =>
  createRoute({ getParentRoute: () => app, path, staticData: { title }, component: () => <Placeholder title={title} step={step} /> })

const admin = createRoute({
  getParentRoute: () => app,
  path: 'admin',
  beforeLoad: async () => {
    const me = await queryClient.ensureQueryData(meQuery)
    if (me?.role !== 'admin') throw redirect({ to: '/' })
  },
})
const adminPage = (path: string, title: string) =>
  createRoute({ getParentRoute: () => admin, path, staticData: { title }, component: () => <Placeholder title={title} step="the admin step" /> })

const tree = root.addChildren([
  app.addChildren([
    page('/', 'Home', 'the listen step'),
    page('library', 'Library', 'the listen step'),
    page('search', 'Search', 'the listen step'),
    page('queue', 'Queue', 'the listen step'),
    page('history', 'History', 'the listen step'),
    page('you', 'You', 'the account step'),
    page('you/facades', 'Facade accounts', 'the account step'),
    page('you/sessions', 'Sessions', 'the account step'),
    page('you/settings', 'Settings', 'the account step'),
    admin.addChildren([adminPage('/', 'Overview'), adminPage('downloads', 'Downloads'), adminPage('logs', 'Logs')]),
  ]),
])

export const router = createRouter({ routeTree: tree, defaultPreload: 'intent' })
