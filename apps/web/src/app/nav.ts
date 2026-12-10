import type { LucideIcon } from 'lucide-react'
import { Clock, Download, House, Music, Shuffle, KeyRound, Library, ListMusic, LayoutGrid, MonitorSmartphone, ScrollText, Search, SlidersHorizontal, User } from 'lucide-react'
import type { Me } from './session'

export interface NavLink { href: string; label: string; icon: LucideIcon }
export interface NavGroup { label: string; links: NavLink[] }

/** the sidebar for this user. admin links only for admins. */
export function navFor(me: Me): NavGroup[] {
  const groups: NavGroup[] = [
    { label: 'listen', links: [
      { href: '/', label: 'Home', icon: House },
      { href: '/library', label: 'Library', icon: Library },
      { href: '/playlists', label: 'Playlists', icon: Music },
      { href: '/mixes', label: 'Mixes', icon: Shuffle },
      { href: '/queue', label: 'Queue', icon: ListMusic },
      { href: '/history', label: 'History', icon: Clock },
    ] },
    { label: 'you', links: [
      { href: '/you/facades', label: 'Facade accounts', icon: KeyRound },
      { href: '/you/sessions', label: 'Sessions', icon: MonitorSmartphone },
      { href: '/you/settings', label: 'Settings', icon: SlidersHorizontal },
    ] },
  ]
  if (me.role === 'admin') {
    groups.push({ label: 'admin', links: [
      { href: '/admin', label: 'Overview', icon: LayoutGrid },
      { href: '/admin/downloads', label: 'Downloads', icon: Download },
      { href: '/admin/logs', label: 'Logs', icon: ScrollText },
    ] })
  }
  return groups
}

/** the nav link a path belongs to: the longest href that prefixes it. */
export function currentLink(groups: NavGroup[], path: string): string {
  if (path.startsWith('/albums/') || path.startsWith('/artists/')) return '/library'
  if (path === '/playing') return '/queue'
  if (path.startsWith('/playlists/')) return path
  const hrefs = groups.flatMap((g) => g.links.map((l) => l.href))
  return hrefs.filter((h) => h === path || (h !== '/' && path.startsWith(`${h}/`))).sort((a, b) => b.length - a.length)[0] ?? path
}

/** the four touch tabs. */
export const tabs = [
  { href: '/', label: 'home', icon: House },
  { href: '/library', label: 'library', icon: Library },
  { href: '/search', label: 'search', icon: Search },
  { href: '/you', label: 'you', icon: User },
] as const

export function tabFor(path: string): string {
  if (['/library', '/albums', '/artists', '/queue', '/history', '/playlists', '/mixes'].some((p) => path.startsWith(p))) return '/library'
  if (path.startsWith('/search')) return '/search'
  if (path.startsWith('/you') || path.startsWith('/admin')) return '/you'
  return '/'
}
