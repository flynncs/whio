import type { ReactNode } from 'react'
import './badge.css'

export type Tone = 'neutral' | 'ok' | 'bad' | 'warn' | 'accent'

/** labels things inline with text. never clickable, never among controls. */
export function Badge({ tone = 'neutral', dot, children }: { tone?: Tone; dot?: boolean; children: ReactNode }) {
  return (
    <span className="w-badge" data-tone={tone}>
      {dot && <StatusDot tone={tone} />}
      {children}
    </span>
  )
}

export function StatusDot({ tone = 'neutral' }: { tone?: Tone }) {
  return <span className="w-dot" data-tone={tone} aria-hidden="true" />
}

/** status is always a dot plus a word, never colour alone. */
export function Status({ tone = 'neutral', children }: { tone?: Tone; children: ReactNode }) {
  return (
    <span className="w-status" data-tone={tone}>
      <StatusDot tone={tone} />
      {children}
    </span>
  )
}
