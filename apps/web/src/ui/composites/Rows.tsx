import type { ReactNode } from 'react'
import { StatusDot, type Tone } from '../primitives/Badge'
import { Artwork } from '../primitives/Artwork'
import './rows.css'

export interface MediaRowProps {
  title: ReactNode
  subtitle?: ReactNode
  cover?: string
  round?: boolean
  artSize?: 32 | 40 | 44
  trailing?: ReactNode
  current?: boolean
  leading?: ReactNode
}

/** art, two lines, trailing value. playlists, artists, search results, up next, and every track list on touch. */
export function MediaRow({ title, subtitle, cover, round, artSize = 40, trailing, current, leading }: MediaRowProps) {
  return (
    <div className="w-mrow" data-current={current || undefined}>
      {leading}
      {cover !== undefined && <Artwork src={cover} size={artSize} round={round} />}
      <span className="txt">
        <span className="t w-ell">{title}</span>
        {subtitle && <span className="w-cap w-ell">{subtitle}</span>}
      </span>
      {trailing && <span className="trail">{trailing}</span>}
    </div>
  )
}

export interface StatusRowProps {
  tone: Tone
  title: ReactNode
  detail?: ReactNode
  /** `bad` turns the detail red, for errors */
  detailTone?: Tone
  /** a thin bar along the bottom of the row: downloads, scans, jobs */
  progress?: { value: number; tone?: 'accent' | 'bad' | 'ok' }
  action?: ReactNode
  selected?: boolean
}

/** status dot, words, one action. connectors, sessions, facade accounts, needs-you lists. */
export function StatusRow({ tone, title, detail, detailTone, action, selected, progress }: StatusRowProps) {
  return (
    <div className="w-srow" data-selected={selected || undefined}>
      <StatusDot tone={tone} />
      <span className="txt">
        <span className="t w-ell">{title}</span>
        {detail && <span className="w-cap w-ell" style={detailTone === 'bad' ? { color: 'var(--love)' } : undefined}>{detail}</span>}
      </span>
      {action}
      {progress && <span className="bar" data-tone={progress.tone ?? 'accent'} aria-hidden="true"><i style={{ width: `${progress.value}%` }} /></span>}
    </div>
  )
}
