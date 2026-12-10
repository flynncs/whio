import type { CSSProperties, ReactNode } from 'react'
import { DensityProvider, useDensity } from '../density'
import { Icon, type IconName } from '../icon'
import { Artwork } from '../primitives/Artwork'
import { IconButton } from '../primitives/Button'
import { SearchField } from '../primitives/TextField'
import { Pane } from './Pane'
import './shell.css'
import { UiLink } from '../link'

export interface NavLink { id: string; label: string; icon?: IconName; href?: string; cover?: string; badge?: ReactNode; badgeTone?: 'accent' | 'bad' }
export interface NavGroup { label: string; links: NavLink[]; action?: { label: string; onPress?: () => void } }

export function NavItem({ link, current }: { link: NavLink; current?: boolean }) {
  return (
    <UiLink className="w-nav" href={link.href ?? `#${link.id}`} aria-current={current ? 'page' : undefined} data-media={link.cover ? true : undefined}>
      {link.cover ? <Artwork src={link.cover} size={24} /> : link.icon && <Icon name={link.icon} />}
      <span className="lab w-ell">{link.label}</span>
      {link.badge !== undefined && <span className="w-cap" data-tone={link.badgeTone}>{link.badge}</span>}
    </UiLink>
  )
}

export interface SidebarProps { groups: NavGroup[]; current: string; user: { name: string; role?: string }; footer?: ReactNode }

/** brand, search, nav groups as panes, then the mini player (if any) and the user. */
export function Sidebar({ groups, current, user, footer }: SidebarProps) {
  return (
    <div className="w-side">
      <span className="brand">whio</span>
      <SearchField placeholder="Search" shortcut="/" />
      {groups.map((g) => (
        <Pane key={g.label} as="nav" label={g.label} className="w-navgroup" action={g.action}>
          {g.links.map((l) => <NavItem key={l.id} link={l} current={l.id === current} />)}
        </Pane>
      ))}
      <div className="grow" />
      {footer}
      <div className="who">
        <span className="av" aria-hidden="true">{user.name[0]?.toUpperCase()}</span>
        <span className="name">{user.name}</span>
        {user.role && <span className="w-cap">{user.role}</span>}
        <IconButton icon="sliders" label="Settings" size="sm" />
      </div>
    </div>
  )
}

export type TouchTab = 'home' | 'library' | 'search' | 'you'
const tabs: Array<{ id: TouchTab; icon: IconName }> = [{ id: 'home', icon: 'home' }, { id: 'library', icon: 'library' }, { id: 'search', icon: 'search' }, { id: 'you', icon: 'user' }]

export function TabBar({ current }: { current: TouchTab }) {
  return (
    <nav className="w-tabbar" aria-label="Main">
      {tabs.map((t) => (
        <UiLink key={t.id} href={t.id === 'home' ? '/' : `/${t.id}`} aria-current={t.id === current ? 'page' : undefined}><Icon name={t.icon} size={20} />{t.id}</UiLink>
      ))}
    </nav>
  )
}

/** touch header. `back` picks the leading icon; `onBack` handles it (defaults to browser history). */
export function MobileHeader({ title, back, onBack, actions }: { title?: ReactNode; back?: 'back' | 'close' | 'down'; onBack?: () => void; actions?: ReactNode }) {
  return (
    <div className="w-mhead" data-back={back ? true : undefined}>
      {back && <IconButton icon={back === 'back' ? 'left' : back === 'close' ? 'x' : 'down'} label={back === 'back' ? 'Back' : 'Close'} onPress={onBack ?? (() => window.history.back())} />}
      <span className="t w-ell">{title}</span>
      {actions}
    </div>
  )
}

export interface AppShellProps {
  sidebar: ReactNode
  main: ReactNode
  /** right pane (desktop only). on touch, put its content in a sheet or its own screen. */
  aside?: ReactNode
  asideWidth?: number
  status?: ReactNode
  /** touch parts */
  touch?: { tab: TouchTab; header?: ReactNode; body?: ReactNode; dock?: ReactNode; footer?: ReactNode; chrome?: boolean; background?: string }
  /** force a density (stories). defaults to the device */
  density?: 'desktop' | 'touch'
}

/** desktop: sidebar · main · optional aside · status bar. touch: header · body · mini player · tabs. */
export function AppShell(props: AppShellProps) {
  return (
    <DensityProvider density={props.density}>
      <ShellInner {...props} />
    </DensityProvider>
  )
}

function ShellInner({ sidebar, main, aside, asideWidth, status, touch }: AppShellProps) {
  if (useDensity() === 'touch' && touch) {
    const chrome = touch.chrome ?? true
    return (
      <div className="w-mshell" style={touch.background ? ({ '--wash-bg': touch.background } as CSSProperties) : undefined}>
        {touch.header}
        <div className="w-mbody">{touch.body ?? main}</div>
        {touch.footer}
        {chrome && touch.dock && <div className="w-mdock">{touch.dock}</div>}
        {chrome && <TabBar current={touch.tab} />}
      </div>
    )
  }
  return (
    <div className="w-shell">
      <div className="cols" data-aside={aside ? true : undefined} style={asideWidth ? ({ '--aside-w': `${asideWidth}px` } as CSSProperties) : undefined}>
        {sidebar}
        {main}
        {aside}
      </div>
      {status}
    </div>
  )
}
