import type { ComponentProps } from 'react'
import { cn } from '@/lib/utils'

/**
 * label/value pairs in mono: album stats, job details.
 *
 * <Facts>
 *   <Fact><FactLabel>tracks</FactLabel><FactValue>11</FactValue></Fact>
 * </Facts>
 */
export function Facts({ className, ...props }: ComponentProps<'dl'>) {
  return <dl data-slot="facts" className={cn('grid grid-cols-[auto_auto] justify-start gap-x-4 gap-y-1 font-mono text-cap/4.5', className)} {...props} />
}

export function Fact({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="fact" className={cn('contents', className)} {...props} />
}

export function FactLabel({ className, ...props }: ComponentProps<'dt'>) {
  return <dt data-slot="fact-label" className={cn('text-fg3', className)} {...props} />
}

export function FactValue({ className, ...props }: ComponentProps<'dd'>) {
  return <dd data-slot="fact-value" className={cn('text-fg1', className)} {...props} />
}
