import { createContext, useContext, type ComponentProps } from 'react'
import { ProgressBar as AriaProgressBar, type ProgressBarProps } from 'react-aria-components'
import { cn } from '@/lib/utils'

const PercentContext = createContext(0)

/**
 * work in progress: downloads, scans, disk use. a 2px track.
 * give it an aria-label, or compose a visible header:
 *
 * <Progress value={62}>
 *   <ProgressHeader><Label>Kaitiaki</Label><ProgressValue /></ProgressHeader>
 *   <ProgressTrack />
 * </Progress>
 *
 * data-tone="bad" | "ok" | "neutral" recolours the fill. with no children it's just the track.
 */
export function Progress({ className, children, ...props }: ProgressBarProps & { 'data-tone'?: 'accent' | 'ok' | 'bad' | 'neutral' }) {
  return (
    <AriaProgressBar data-slot="progress" className={cn('group/progress flex min-w-0 flex-col gap-1.5', className as string)} {...props}>
      {(rp) => (
        <PercentContext.Provider value={rp.percentage ?? 0}>
          {typeof children === 'function' ? children(rp) : (children ?? <ProgressTrack />)}
        </PercentContext.Provider>
      )}
    </AriaProgressBar>
  )
}

export function ProgressHeader({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="progress-header" className={cn('flex items-baseline gap-2 text-small text-fg1 *:data-[slot=label]:flex-1 *:data-[slot=label]:truncate', className)} {...props} />
}

/** the percentage, or children to replace it ("403 · retry in 4m"). */
export function ProgressValue({ className, children, ...props }: ComponentProps<'span'>) {
  const pct = useContext(PercentContext)
  return (
    <span data-slot="progress-value" className={cn('min-w-8 text-right font-mono text-num text-fg3 tabular-nums', className)} {...props}>
      {children ?? `${Math.round(pct)}%`}
    </span>
  )
}

export function ProgressTrack({ className }: { className?: string }) {
  const pct = useContext(PercentContext)
  return (
    <span data-slot="progress-track" className={cn('relative block h-0.5 min-w-0 bg-line', className)}>
      <span
        className="absolute inset-y-0 left-0 bg-acc group-data-[tone=bad]/progress:bg-love group-data-[tone=neutral]/progress:bg-fg1 group-data-[tone=ok]/progress:bg-ok"
        style={{ width: `${pct}%` }}
      />
    </span>
  )
}
