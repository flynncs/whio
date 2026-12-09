import { createContext, useContext, useSyncExternalStore, type ReactNode } from 'react'

export type Density = 'desktop' | 'touch'
const DensityContext = createContext<Density | null>(null)

const query = '(max-width: 720px), (pointer: coarse)'
const subscribe = (cb: () => void) => {
  const m = window.matchMedia(query)
  m.addEventListener('change', cb)
  return () => m.removeEventListener('change', cb)
}

/** touch on phones and coarse pointers, unless a Density provider says otherwise. */
export function useDensity(): Density {
  const forced = useContext(DensityContext)
  const touch = useSyncExternalStore(subscribe, () => window.matchMedia(query).matches, () => false)
  return forced ?? (touch ? 'touch' : 'desktop')
}

/** force a density for a subtree, and set data-density so css scales follow. */
export function DensityProvider({ density, children }: { density?: Density; children: ReactNode }) {
  const auto = useDensity()
  const d = density ?? auto
  return (
    <DensityContext.Provider value={d}>
      <div data-density={d} style={{ display: 'contents' }}>
        {children}
      </div>
    </DensityContext.Provider>
  )
}
