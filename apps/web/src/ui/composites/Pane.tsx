import type { CSSProperties, ReactNode } from 'react'
import { cx } from '../cx'
import './pane.css'

export interface PaneTab { id: string; label: string }

export interface PaneProps {
  /** mono label on the top line, e.g. "library / albums / mossbank" */
  label?: ReactNode
  /** tabs drawn on the line instead of a label */
  tabs?: PaneTab[]
  selectedTab?: string
  onTabChange?: (id: string) => void
  /** one action on the right of the line */
  action?: { label: string; onPress?: () => void }
  tone?: 'accent' | 'bad'
  /** darker well, for logs */
  well?: boolean
  /** album wash gradient behind the top */
  wash?: boolean
  /** css padding for the body; touch uses padTouch */
  pad?: string
  padTouch?: string
  gap?: number
  as?: 'section' | 'main' | 'aside' | 'nav'
  className?: string
  style?: CSSProperties
  children?: ReactNode
  'aria-label'?: string
}

/** 1px hairline box with its label on the top line. on touch it becomes a full-bleed section. */
export function Pane({ label, tabs, selectedTab, onTabChange, action, tone, well, wash, pad, padTouch, gap, as: Tag = 'section', className, style, children, ...rest }: PaneProps) {
  const vars = { ...style, ...(pad && { '--pad': pad }), ...(padTouch && { '--pad-touch': padTouch }), ...(gap !== undefined && { '--gap': `${gap}px` }) } as CSSProperties
  return (
    <Tag className={cx('w-pane', className)} data-tone={tone} data-well={well || undefined} data-wash={wash || undefined} style={vars} aria-label={rest['aria-label'] ?? (typeof label === 'string' ? label : undefined)}>
      {tabs ? (
        <span className="w-pane-lbl" role="tablist">
          {tabs.map((t) => (
            <button key={t.id} role="tab" aria-selected={t.id === selectedTab} onClick={() => onTabChange?.(t.id)}>{t.label}</button>
          ))}
        </span>
      ) : label ? <span className="w-pane-lbl">{label}</span> : null}
      {action && <span className="w-pane-act"><button onClick={action.onPress}>{action.label}</button></span>}
      <div className="w-pane-body">{children}</div>
    </Tag>
  )
}
