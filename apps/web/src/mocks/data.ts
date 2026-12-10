// fixture data for stories. not used by the app.
import type { LucideIcon } from 'lucide-react'
import {
  Cable, Clock, Download, House, KeyRound, LayoutGrid, Library, ListMusic, MonitorSmartphone, ScrollText, Shuffle, SlidersHorizontal, Users,
} from 'lucide-react'
import type { RowView, TileView, TrackView } from '@/lib/types'

export interface LogEntry { id: string; at: string; level: 'info' | 'ok' | 'warn' | 'err'; source?: string; message: string }
export interface NavLink { id: string; label: string; icon?: LucideIcon; cover?: string; badge?: number; tone?: 'accent' | 'bad' }
export interface NavGroup { label: string; links: NavLink[]; action?: string }

export const cover = (n: number) => `./covers/c${n}.jpg`

export const moss = { accent: '#aac994', wash: '#12190d' }
export const blue = { accent: '#74a7e8', wash: '#0f1621' }
export const rose = { accent: '#edaaa5', wash: '#201111' }

export const mossbank: TrackView[] = [
  { id: 't1', title: 'Harakeke', artist: 'Pōkeka', album: 'Mossbank', duration: '3:58', plays: 88, loved: true, cover: cover(3) },
  { id: 't2', title: 'Kererū', artist: 'Pōkeka', album: 'Mossbank', duration: '3:58', plays: 214, loved: true, cover: cover(3) },
  { id: 't3', title: 'Ponga line', artist: 'Pōkeka', featuring: 'Ana Kerei', album: 'Mossbank', duration: '4:21', plays: 61, cover: cover(3) },
  { id: 't4', title: 'Mossbank', artist: 'Pōkeka', album: 'Mossbank', duration: '5:12', plays: 140, loved: true, cover: cover(3) },
  { id: 't5', title: 'Tītī', artist: 'Pōkeka', album: 'Mossbank', duration: '2:44', plays: 33, cover: cover(3) },
  { id: 't6', title: 'Slow water', artist: 'Pōkeka', album: 'Mossbank', duration: '4:05', plays: 72, cover: cover(3) },
  { id: 't7', title: 'Fog on the saddle', artist: 'Pōkeka', album: 'Mossbank', duration: '6:30', plays: 49, cover: cover(3) },
  { id: 't8', title: 'Raupō', artist: 'Pōkeka', featuring: 'The Totara Set', album: 'Mossbank', duration: '3:17', plays: 27, cover: cover(3) },
  { id: 't9', title: 'Home paddock', artist: 'Pōkeka', album: 'Mossbank', duration: '4:48', plays: 55, cover: cover(3) },
]

export const lateDrives: TrackView[] = [
  { id: 'p1', title: 'Kererū', artist: 'Pōkeka', album: 'Mossbank', duration: '3:58', cover: cover(3) },
  { id: 'p2', title: 'Blue duck, fast water', artist: 'Tarn & Scree', album: 'Kaitiaki', duration: '5:03', cover: cover(2) },
  { id: 'p3', title: 'Night rivers', artist: 'Ana Kerei', album: 'Hui', duration: '4:40', cover: cover(7) },
  { id: 'p4', title: 'Ridge', artist: 'Low Saddle', album: 'Ridge', duration: '3:31', cover: cover(5) },
  { id: 'p5', title: 'Hui', artist: 'Ana Kerei', album: 'Hui', duration: '4:12', cover: cover(6) },
  { id: 'p6', title: 'Kahu', artist: 'Pōkeka', album: 'Kahu', duration: '3:47', cover: cover(1) },
  { id: 'p7', title: 'Harbour lights', artist: 'Ana Kerei', album: 'Hui', duration: '5:20', cover: cover(8) },
  { id: 'p8', title: 'Greywater', artist: 'Pōkeka', album: 'Greywater (live)', duration: '6:02', cover: cover(4) },
  { id: 'p9', title: 'Slow water', artist: 'Pōkeka', album: 'Mossbank', duration: '4:05', cover: cover(3), unavailable: 'not on disk · resolving' },
]

export const upNext: TrackView[] = [
  { id: 'u1', title: 'Mossbank', artist: 'Pōkeka', duration: '5:12', cover: cover(3) },
  { id: 'u2', title: 'Tītī', artist: 'Pōkeka', duration: '2:44', cover: cover(3) },
  { id: 'u3', title: 'Blue duck, fast water', artist: 'Tarn & Scree', duration: '5:03', cover: cover(2) },
  { id: 'u4', title: 'Night rivers', artist: 'Ana Kerei', duration: '4:40', cover: cover(7) },
]

export const playing = { track: { ...mossbank[1] }, state: { playing: true, shuffle: true, repeat: 'off' as const, position: 72, duration: 238 } }

export const lyrics = [
  { at: '00:41', text: 'Heavy wings above the paddock' },
  { at: '00:46', text: 'Sound like someone shaking out a sheet' },
  { at: '00:52', text: 'You said that one has been here longer' },
  { at: '00:57', text: 'Than the fence or the road or me' },
  { at: '01:04', text: '' },
  { at: '01:06', text: 'Kererū, kererū' },
  { at: '01:12', text: 'Fat on the miro, slow to move' },
  { at: '01:18', text: 'Kererū, kererū' },
  { at: '01:23', text: 'I would wait all winter too' },
  { at: '01:31', text: 'Moss on the gate where your hand used to be' },
  { at: '01:37', text: 'Rain in the gutter, the creek in the tree' },
  { at: '01:44', text: 'Heavy wings and the light going green' },
]

export const listenNav = (): NavGroup[] => [
  { label: 'listen', links: [
    { id: 'home', label: 'Home', icon: House }, { id: 'library', label: 'Library', icon: Library }, { id: 'mixes', label: 'Mixes', icon: Shuffle },
    { id: 'queue', label: 'Queue', icon: ListMusic }, { id: 'history', label: 'History', icon: Clock },
  ] },
  { label: 'playlists', action: '+ new', links: [
    { id: 'dm1', label: 'Daily Mix 1', cover: cover(1), badge: 50 }, { id: 'dm2', label: 'Daily Mix 2', cover: cover(3), badge: 50 },
    { id: 'dw', label: 'Discover Weekly', cover: cover(7), badge: 30 }, { id: 'late', label: 'Late drives', cover: cover(8), badge: 64 },
    { id: 'hut', label: 'Hut playlist', cover: cover(6), badge: 22 },
  ] },
]

export const manageNav = (admin = true): NavGroup[] => [
  { label: 'you', links: [{ id: 'facades', label: 'Facade accounts', icon: KeyRound }, { id: 'sessions', label: 'Sessions', icon: MonitorSmartphone }, { id: 'settings', label: 'Settings', icon: SlidersHorizontal }] },
  ...(admin ? [{ label: 'admin', links: [
    { id: 'overview', label: 'Overview', icon: LayoutGrid }, { id: 'users', label: 'Users', icon: Users },
    { id: 'downloads', label: 'Downloads', icon: Download, badge: 3, tone: 'accent' as const },
    { id: 'connectors', label: 'Connectors', icon: Cable, badge: 1, tone: 'bad' as const }, { id: 'logs', label: 'Logs', icon: ScrollText },
  ] }] : []),
  { label: 'listen', links: [{ id: 'home', label: 'Home', icon: House }, { id: 'library', label: 'Library', icon: Library }] },
]

export const logs: LogEntry[] = [
  ['22:31:04', 'info', 'scan', 'scan finished · 0 changed · 1.8s'], ['22:30:52', 'ok', 'download', 'done · torrent mist (ep) · 4 tracks'],
  ['22:30:11', 'info', 'stream', 'transcode · kererū → opus 160k · symfonium'], ['22:29:47', 'warn', 'lastfm', '401 token expired · scrobble queued (3)'],
  ['22:29:02', 'info', 'mixes', 'daily mix rebuilt · 2 mixes · 100 tracks'], ['22:28:40', 'info', 'auth', 'session started · flynn · firefox'],
  ['22:27:13', 'err', 'download', 'failed · night rivers · 403 from source · retry 2/5 in 4m'], ['22:26:58', 'info', 'resolver', '12 lookups · 11 matched · 1 ambiguous'],
  ['22:25:31', 'info', 'jobs', 'claimed · download #2207 · worker-1'], ['22:24:09', 'ok', 'listens', 'recorded · braided · ana'],
  ['22:22:40', 'info', 'facade', 'subsonic getCoverArt · 38 req/min'], ['22:21:15', 'info', 'scan', 'scan started · /music · watcher'],
  ['22:20:02', 'warn', 'disk', '/music 91% inode use on tmp volume'], ['22:18:44', 'info', 'auth', 'pocket id · token refreshed · ana'],
  ['22:17:30', 'ok', 'download', 'done · ridge · 1 track'], ['22:16:12', 'info', 'jobs', 'claimed · download #2206 · worker-2'],
].map(([at, level, source, message], i) => ({ id: `l${i}`, at, level: level as LogEntry['level'], source, message }))

export const facades = [
  { id: 'f1', name: 'Symfonium · phone', used: '2 min ago', ip: '10.0.4.22' },
  { id: 'f2', name: 'Feishin · desktop', used: 'yesterday', ip: '10.0.4.15' },
  { id: 'f3', name: 'Car head unit', used: '3 days ago', ip: '—' },
  { id: 'f4', name: 'Old tablet', used: '41 days ago', ip: '—', stale: true },
  { id: 'f5', name: 'Kitchen speaker', used: 'just now', ip: '—', fresh: true },
]

const albumNames = [['Mossbank', 'Pōkeka'], ['Kaitiaki', 'Tarn & Scree'], ['Hui', 'Ana Kerei'], ['Ridge', 'Low Saddle'], ['Kahu', 'Pōkeka'], ['Greywater', 'Pōkeka'], ['Low tide', 'Ana Kerei'], ['Saddle', 'Low Saddle']]

export const albumTiles: TileView[] = [...albumNames, ...albumNames].map(([title, artist], i) => ({
  id: `a${i}`, title, sub: artist, cover: cover((i % 8) + 1), href: '#album',
}))

export const artistTiles: TileView[] = ['Pōkeka', 'Tarn & Scree', 'Ana Kerei', 'Low Saddle', 'The Totara Set'].map((title, i) => ({
  id: `r${i}`, title, sub: `${5 - i} albums`, cover: cover(((i * 3) % 8) + 1), href: '#artist', round: true,
}))

export const historyDays: Array<{ label: string; rows: RowView[] }> = [
  { label: 'today', rows: lateDrives.slice(0, 4).map((t, i) => ({ id: `h${i}`, title: t.title, sub: t.artist, cover: t.cover, href: '#album', meta: ['9:12 pm', '9:08 pm', '9:03 pm', '8:41 pm'][i] })) },
  { label: 'yesterday', rows: lateDrives.slice(4, 8).map((t, i) => ({ id: `y${i}`, title: t.title, sub: t.artist, cover: t.cover, href: '#album', meta: ['11:40 pm', '11:35 pm', '7:02 pm', '6:58 pm'][i] })) },
]
