import type { CSSProperties, ReactNode } from 'react'
import './page.css'

/** the scrolling main column of a desktop screen. header stays put, content scrolls. on touch it's a plain column (the shell scrolls). */
export function Page({ header, children, label }: { header?: ReactNode; children: ReactNode; label?: string }) {
  return (
    <main className="w-page" aria-label={label}>
      {header && <div className="w-page-head">{header}</div>}
      <div className="w-page-body">{children}</div>
    </main>
  )
}

/** side-by-side panes. `cols` is a grid-template-columns value from fr units, e.g. "2fr 1fr". one column on touch. */
export function Columns({ cols = '1fr 1fr', children }: { cols?: string; children: ReactNode }) {
  return <div className="w-columns" style={{ '--cols': cols } as CSSProperties}>{children}</div>
}

/** a column of form fields at a readable width. fields inside never stretch across a wide pane. */
export function FormStack({ children }: { children: ReactNode }) {
  return <div className="w-form">{children}</div>
}
