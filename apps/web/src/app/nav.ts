import type { NavGroup, TouchTab } from '@ui'
import type { Me } from './session'

/** the sidebar for this user. admin links only for admins. */
export function navFor(me: Me): NavGroup[] {
  const groups: NavGroup[] = [
    { label: 'listen', links: [
      { id: '/', label: 'Home', icon: 'home', href: '/' },
      { id: '/library', label: 'Library', icon: 'library', href: '/library' },
      { id: '/queue', label: 'Queue', icon: 'queue', href: '/queue' },
      { id: '/history', label: 'History', icon: 'history', href: '/history' },
    ] },
    { label: 'you', links: [
      { id: '/you/facades', label: 'Facade accounts', icon: 'key', href: '/you/facades' },
      { id: '/you/sessions', label: 'Sessions', icon: 'devices', href: '/you/sessions' },
      { id: '/you/settings', label: 'Settings', icon: 'sliders', href: '/you/settings' },
    ] },
  ]
  if (me.role === 'admin') {
    groups.push({ label: 'admin', links: [
      { id: '/admin', label: 'Overview', icon: 'grid', href: '/admin' },
      { id: '/admin/downloads', label: 'Downloads', icon: 'download', href: '/admin/downloads' },
      { id: '/admin/logs', label: 'Logs', icon: 'logs', href: '/admin/logs' },
    ] })
  }
  return groups
}

/** the nav link a path belongs to: the longest href that prefixes it. */
export function currentLink(groups: NavGroup[], path: string): string {
  const hrefs = groups.flatMap((g) => g.links.map((l) => l.href ?? l.id))
  return hrefs.filter((h) => h === path || (h !== '/' && path.startsWith(`${h}/`))).sort((a, b) => b.length - a.length)[0] ?? path
}

export function tabFor(path: string): TouchTab {
  if (path.startsWith('/library') || path.startsWith('/queue') || path.startsWith('/history')) return 'library'
  if (path.startsWith('/search')) return 'search'
  if (path.startsWith('/you') || path.startsWith('/admin')) return 'you'
  return 'home'
}
