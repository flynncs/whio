import type { ReactNode } from 'react'
import './splash.css'

/** full-screen centred state outside the app shell: loading, sign-in, can't connect. empty shows the brand mark only. */
export function Splash({ children }: { children?: ReactNode }) {
  return (
    <main className="w-splash" aria-busy={children ? undefined : true}>
      <span className="brand">whio</span>
      {children && <div className="box">{children}</div>}
    </main>
  )
}
