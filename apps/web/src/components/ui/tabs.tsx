import type { ComponentProps } from 'react'
import {
  Tab as AriaTab, TabList as AriaTabList, TabPanel as AriaTabPanel, Tabs as AriaTabs,
  type TabListProps, type TabPanelProps, type TabProps, type TabsProps,
} from 'react-aria-components'
import { cn } from '@/lib/utils'

/**
 * views of the same thing.
 *
 * <Tabs>
 *   <TabList aria-label="Downloads">
 *     <Tab id="active">Active <TabCount>3</TabCount></Tab>
 *     <Tab id="failed" data-tone="bad">Failed <TabCount>1</TabCount></Tab>
 *   </TabList>
 *   <TabPanel id="active">…</TabPanel>
 * </Tabs>
 *
 * inside a pane, put a `TabList variant="line"` in the PaneLabel so the tabs sit on the pane's top line.
 */
export function Tabs({ className, ...props }: TabsProps) {
  return <AriaTabs data-slot="tabs" className={cn('flex min-w-0 flex-col', className as string)} {...props} />
}

export function TabList<T extends object>({ className, variant = 'default', ...props }: TabListProps<T> & { variant?: 'default' | 'line' }) {
  return (
    <AriaTabList
      data-slot="tab-list"
      data-variant={variant}
      className={cn('group/tabs flex', variant === 'default' && 'overflow-x-auto border-b border-line [scrollbar-width:none]', variant === 'line' && 'gap-3.5', className as string)}
      {...props}
    />
  )
}

export function Tab({ className, ...props }: TabProps & { 'data-tone'?: 'bad' }) {
  return (
    <AriaTab
      data-slot="tab"
      className={cn(
        'group/tab flex cursor-default items-center gap-2 whitespace-nowrap text-fg2 outline-none hovered:text-fg data-[tone=bad]:text-love',
        'group-data-[variant=default]/tabs:h-8.5 group-data-[variant=default]/tabs:px-3.5 touch:group-data-[variant=default]/tabs:h-11',
        'group-data-[variant=default]/tabs:selected:text-fg0 group-data-[variant=default]/tabs:selected:shadow-[inset_0_-2px_0_var(--brand)]',
        'group-data-[variant=line]/tabs:font-mono group-data-[variant=line]/tabs:text-cap group-data-[variant=line]/tabs:text-fg3 group-data-[variant=line]/tabs:selected:text-acc',
        'focus-visible:ring-1 focus-visible:ring-brand',
        className as string,
      )}
      {...props}
    />
  )
}

export function TabCount({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="tab-count" className={cn('font-mono text-cap text-fg3 group-data-[tone=bad]/tab:text-love', className)} {...props} />
}

export function TabPanel({ className, ...props }: TabPanelProps) {
  return <AriaTabPanel data-slot="tab-panel" className={cn('min-h-0 outline-none', className as string)} {...props} />
}
