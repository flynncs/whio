import type { ComponentProps } from 'react'
import { cn } from '@/lib/utils'

/**
 * one row of numbers split by hairlines. 2 across on touch.
 *
 * <Stats className="grid-cols-4">
 *   <Stat>
 *     <StatLabel>tracks</StatLabel>
 *     <StatValue>18,204</StatValue>
 *     <StatDelta data-tone="ok">+212 this week</StatDelta>
 *   </Stat>
 * </Stats>
 */
export function Stats({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="stats" className={cn('grid auto-cols-fr grid-flow-col touch:grid-flow-row touch:grid-cols-2', className)} {...props} />
}

export function Stat({ className, ...props }: ComponentProps<'div'>) {
  return (
    <div
      data-slot="stat"
      className={cn(
        'flex min-w-0 flex-col gap-0.5 border-l border-line px-4.5 pt-3.5 pb-3 first:border-l-0',
        'touch:border-b touch:border-l-0 touch:px-4 touch:py-3 touch:odd:border-r',
        className,
      )}
      {...props}
    />
  )
}

export function StatLabel({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="stat-label" className={cn('font-mono text-cap text-fg3', className)} {...props} />
}

export function StatValue({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="stat-value" className={cn('text-[24px]/8 font-medium tracking-[-0.02em] text-fg0', className)} {...props} />
}

/** the change. data-tone="ok" or "bad" colours it. */
export function StatDelta({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="stat-delta" className={cn('font-mono text-cap text-fg3 data-[tone=bad]:text-love data-[tone=ok]:text-ok', className)} {...props} />
}
