import type { ComponentProps } from 'react'
import type { ButtonProps, LinkProps } from 'react-aria-components'
import { cn } from '@/lib/utils'
import { Button } from './button'
import { Link } from './link'

/**
 * the desktop app frame: sidebar, main, optional aside, status bar along the bottom.
 * the aside column appears when a ShellAside is present.
 *
 * <Shell>
 *   <Sidebar>…</Sidebar>
 *   <Page>…</Page>
 *   <ShellAside>…</ShellAside>
 *   <StatusBar>…</StatusBar>
 * </Shell>
 *
 * on touch use MobileShell instead.
 */
export function Shell({ className, ...props }: ComponentProps<'div'>) {
  return (
    <div
      data-slot="shell"
      className={cn(
        'grid h-dvh grid-cols-[var(--spacing-sidebar)_minmax(0,1fr)] grid-rows-[minmax(0,1fr)_auto] gap-x-gutter bg-bg px-gutter pt-5',
        'has-[>[data-slot=shell-aside]]:grid-cols-[var(--spacing-sidebar)_minmax(0,1fr)_var(--spacing-aside)]',
        '*:data-[slot=status-bar]:col-span-full *:data-[slot=status-bar]:-mx-gutter *:data-[slot=status-bar]:mt-gutter not-has-[>[data-slot=status-bar]]:pb-gutter',
        className,
      )}
      {...props}
    />
  )
}

/** the right column. change its width with a style or class that sets --spacing-aside on the Shell. */
export function ShellAside({ className, ...props }: ComponentProps<'aside'>) {
  return <aside data-slot="shell-aside" className={cn('flex min-h-0 min-w-0 flex-col', className)} {...props} />
}

/**
 * brand, search, nav groups, then the mini player and the user at the bottom.
 *
 * <Sidebar>
 *   <Brand />
 *   <SearchField …/>
 *   <SidebarGroup>
 *     <PaneLabel>library</PaneLabel>
 *     <SidebarGroupContent>
 *       <SidebarItem href="/" aria-current="page"><House />Home</SidebarItem>
 *     </SidebarGroupContent>
 *   </SidebarGroup>
 *   <SidebarFooter>…</SidebarFooter>
 * </Sidebar>
 */
export function Sidebar({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="sidebar" className={cn('flex min-h-0 min-w-0 flex-col gap-5 *:data-[slot=brand]:h-7 *:data-[slot=brand]:px-2', className)} {...props} />
}

/** a nav pane. put a PaneLabel (and maybe a PaneAction) inside, then SidebarGroupContent. */
export function SidebarGroup({ className, ...props }: ComponentProps<'nav'>) {
  return <nav data-slot="sidebar-group" className={cn('group/pane relative flex min-w-0 flex-col rounded-ui border border-line', className)} {...props} />
}

export function SidebarGroupContent({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="sidebar-group-content" className={cn('flex flex-col px-1.5 pt-3.5 pb-1.5', className)} {...props} />
}

/** a nav link. set aria-current="page" on the current one. */
export function SidebarItem({ className, ...props }: LinkProps) {
  return (
    <Link
      data-slot="sidebar-item"
      className={cn(
        'flex h-row-nav items-center gap-2.5 rounded-ui px-2.5 text-fg1 hovered:bg-s1 [&>svg]:size-4 [&>svg]:shrink-0',
        'has-[>img]:h-9 aria-[current=page]:bg-s2 aria-[current=page]:text-fg0 aria-[current=page]:shadow-[inset_2px_0_0_var(--brand)]',
        className as string,
      )}
      {...props}
    />
  )
}

export function SidebarItemLabel({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="sidebar-item-label" className={cn('min-w-0 flex-1 truncate', className)} {...props} />
}

/** a count or state after the label. data-tone="accent" | "bad". */
export function SidebarItemBadge({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="sidebar-item-badge" className={cn('font-mono text-cap text-fg3 data-[tone=accent]:text-brand data-[tone=bad]:text-love', className)} {...props} />
}

/** pinned to the bottom. */
export function SidebarFooter({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="sidebar-footer" className={cn('mt-auto flex flex-col gap-5', className)} {...props} />
}

/**
 * <SidebarUser>
 *   <Avatar>F</Avatar>
 *   <SidebarUserName>flynn</SidebarUserName>
 *   <SidebarItemBadge>admin</SidebarItemBadge>
 *   <Button size="icon-sm" …/>
 * </SidebarUser>
 */
export function SidebarUser({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="sidebar-user" className={cn('flex items-center gap-2.5 pr-1 pl-2', className)} {...props} />
}

export function SidebarUserName({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="sidebar-user-name" className={cn('min-w-0 flex-1 truncate', className)} {...props} />
}

/** a square with an initial. */
export function Avatar({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="avatar" aria-hidden className={cn('grid size-7 shrink-0 place-items-center bg-s3 text-[12px] font-semibold text-fg1 uppercase', className)} {...props} />
}

/**
 * the phone frame: header, scrolling body, mini player dock, tabs.
 *
 * <MobileShell>
 *   <MobileHeader>…</MobileHeader>
 *   <MobileBody>…</MobileBody>
 *   <MobileDock><MiniPlayer>…</MiniPlayer></MobileDock>
 *   <TabBar>…</TabBar>
 * </MobileShell>
 */
export function MobileShell({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="mobile-shell" className={cn('flex h-dvh flex-col overflow-hidden bg-bg', className)} {...props} />
}

/** title on the left, actions on the right. a MobileHeaderBack goes first. */
export function MobileHeader({ className, ...props }: ComponentProps<'header'>) {
  return (
    <header
      data-slot="mobile-header"
      className={cn('flex h-12 flex-none items-center gap-1 pt-[env(safe-area-inset-top,0)] pr-2 pl-4 has-[>[data-slot=mobile-header-back]]:pl-1', className)}
      {...props}
    />
  )
}

export function MobileHeaderTitle({ className, ...props }: ComponentProps<'h1'>) {
  return <h1 data-slot="mobile-header-title" className={cn('min-w-0 flex-1 truncate text-[17px] font-semibold text-fg0', className)} {...props} />
}

/** goes back in history unless you pass onPress. put the icon inside (ChevronLeft, X or ChevronDown). */
export function MobileHeaderBack({ onPress, ...props }: ButtonProps) {
  return <Button data-slot="mobile-header-back" variant="ghost" size="icon" onPress={onPress ?? (() => window.history.back())} {...props} />
}

export function MobileBody({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="mobile-body" className={cn('flex min-h-0 flex-1 flex-col gap-5.5 overflow-auto py-3 *:flex-none', className)} {...props} />
}

export function MobileDock({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="mobile-dock" className={cn('flex-none px-2 pb-2', className)} {...props} />
}

/**
 * the four touch tabs.
 *
 * <TabBar>
 *   <TabBarItem href="/" aria-current="page"><House />home</TabBarItem>
 * </TabBar>
 */
export function TabBar({ className, ...props }: ComponentProps<'nav'>) {
  return (
    <nav
      data-slot="tab-bar"
      aria-label="Main"
      className={cn('box-content grid h-14 flex-none auto-cols-fr grid-flow-col border-t border-line bg-bg pb-[env(safe-area-inset-bottom,0)]', className)}
      {...props}
    />
  )
}

export function TabBarItem({ className, ...props }: LinkProps) {
  return (
    <Link
      data-slot="tab-bar-item"
      className={cn(
        'flex flex-col items-center justify-center gap-0.75 font-mono text-[10px] text-fg3 focus-visible:ring-inset [&>svg]:size-5',
        'aria-[current=page]:text-fg0 aria-[current=page]:[&>svg]:text-brand',
        className as string,
      )}
      {...props}
    />
  )
}
