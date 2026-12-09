// layout helpers for stories only.
import type { ReactNode } from 'react'
import { DensityProvider } from '../ui'

export function Spec({ title, note, children, width }: { title: string; note?: string; children: ReactNode; width?: number }) {
  return (
    <section style={{ display: 'flex', flexDirection: 'column', gap: 12, maxWidth: width }}>
      <span className="w-cap" style={{ color: 'var(--fg2)' }}>{title}</span>
      <div style={{ display: 'flex', gap: 10, alignItems: 'center', flexWrap: 'wrap' }}>{children}</div>
      {note && <p className="w-small" style={{ margin: 0, color: 'var(--fg2)', maxWidth: 640 }}>{note}</p>}
    </section>
  )
}

export function Stack({ children, gap = 28 }: { children: ReactNode; gap?: number }) {
  return <div style={{ display: 'flex', flexDirection: 'column', gap }}>{children}</div>
}

/** render the same thing at desktop and touch density, side by side. */
export function BothDensities({ children, touchWidth = 390 }: { children: ReactNode; touchWidth?: number }) {
  return (
    <div style={{ display: 'flex', gap: 40, alignItems: 'flex-start', flexWrap: 'wrap' }}>
      <div style={{ flex: 1, minWidth: 480 }}>
        <span className="w-cap">desktop</span>
        <div style={{ marginTop: 12 }}><DensityProvider density="desktop">{children}</DensityProvider></div>
      </div>
      <div style={{ width: touchWidth }}>
        <span className="w-cap">touch</span>
        <div style={{ marginTop: 12, border: '1px solid var(--line)', paddingBottom: 12 }}><DensityProvider density="touch">{children}</DensityProvider></div>
      </div>
    </div>
  )
}
