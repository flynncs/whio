// layout helpers for stories only.
import type { ComponentProps, ReactNode } from 'react'
import { DensityProvider } from '@/lib/density'
import { cn } from '@/lib/utils'

/** a labelled row of examples with an optional note under it. */
export function Spec({ title, note, children, className }: { title: string; note?: string; children: ReactNode; className?: string }) {
  return (
    <section className="flex flex-col gap-3">
      <span className="font-mono text-cap text-fg2">{title}</span>
      <div className={cn('flex flex-wrap items-center gap-2.5', className)}>{children}</div>
      {note && <p className="max-w-160 text-small text-fg2">{note}</p>}
    </section>
  )
}

export function Stack({ className, ...props }: ComponentProps<'div'>) {
  return <div className={cn('flex flex-col gap-7', className)} {...props} />
}

/** the same thing at desktop and touch density, side by side. */
export function BothDensities({ children }: { children: ReactNode }) {
  return (
    <div className="flex flex-wrap items-start gap-10">
      <div className="min-w-120 flex-1">
        <span className="font-mono text-cap text-fg3">desktop</span>
        <div className="mt-3"><DensityProvider density="desktop">{children}</DensityProvider></div>
      </div>
      <div className="w-97.5">
        <span className="font-mono text-cap text-fg3">touch</span>
        <div className="mt-3 border border-line pb-3"><DensityProvider density="touch">{children}</DensityProvider></div>
      </div>
    </div>
  )
}
