import type { CSSProperties, ReactNode } from 'react'
import { Artwork } from '../primitives/Artwork'
import { IconButton } from '../primitives/Button'
import './misc.css'
import { UiLink } from '../link'

/** cover, title, mono subtitle. hover reveals a play button. */
export function AlbumCard({ cover, title, subtitle, href = '#', onPlay }: { cover?: string; title: string; subtitle?: string; href?: string; onPlay?: () => void }) {
  return (
    <div className="w-card">
      <span className="art">
        <UiLink href={href} aria-label={title}><Artwork src={cover} size="fill" /></UiLink>
        {onPlay && <IconButton icon="play" label={`Play ${title}`} variant="primary" onPress={onPlay} />}
      </span>
      <span>
        <UiLink href={href} className="t w-ell">{title}</UiLink>
        {subtitle && <span className="w-cap w-ell" style={{ display: 'block' }}>{subtitle}</span>}
      </span>
    </div>
  )
}

/** grid on desktop, a sideways scrolling row on touch. */
export function CardRow({ cols = 5, touchWidth = 132, children }: { cols?: number; touchWidth?: number; children: ReactNode }) {
  return <div className="w-cards" style={{ '--cols': cols, '--touch-w': `${touchWidth}px` } as CSSProperties}>{children}</div>
}
