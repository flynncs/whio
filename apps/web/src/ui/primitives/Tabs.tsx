import type { ReactNode } from 'react'
import { Tab as AriaTab, TabList, TabPanel as AriaTabPanel, Tabs as AriaTabs, type Key, type TabsProps as AriaTabsProps } from 'react-aria-components'
import './tabs.css'

export interface TabItem { id: Key; label: string; count?: number | string; tone?: 'bad' }

/** page tabs with optional counts. for tabs inside a pane, use Pane's tabs prop. */
export function Tabs({ items, children, ...rest }: Omit<AriaTabsProps, 'className' | 'children'> & { items: TabItem[]; children?: ReactNode }) {
  return (
    <AriaTabs className="w-tabs" {...rest}>
      <TabList className="w-tablist" aria-label={rest['aria-label']}>
        {items.map((t) => (
          <AriaTab key={t.id} id={t.id} className="w-tab" data-tone={t.tone}>
            {t.label}
            {t.count !== undefined && <span className="n">{t.count}</span>}
          </AriaTab>
        ))}
      </TabList>
      {children}
    </AriaTabs>
  )
}

export function TabPanel({ id, children }: { id: Key; children: ReactNode }) {
  return <AriaTabPanel id={id} className="w-tabpanel">{children}</AriaTabPanel>
}
