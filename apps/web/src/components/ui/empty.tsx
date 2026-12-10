import type { ComponentProps } from 'react'
import { cn } from '@/lib/utils'

/**
 * icon, one line, one sentence, one action.
 *
 * <Empty>
 *   <EmptyIcon><Inbox /></EmptyIcon>
 *   <EmptyTitle>Nothing downloading</EmptyTitle>
 *   <EmptyDescription>Search for an album and hit get.</EmptyDescription>
 *   <Button>Search</Button>
 * </Empty>
 */
export function Empty({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="empty" className={cn('flex flex-col items-center gap-2.5 px-5 py-9 text-center', className)} {...props} />
}

export function EmptyIcon({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="empty-icon" aria-hidden className={cn('text-fg3 [&_svg]:size-6', className)} {...props} />
}

export function EmptyTitle({ className, ...props }: ComponentProps<'h3'>) {
  return <h3 data-slot="empty-title" className={cn('text-h3 text-fg0', className)} {...props} />
}

export function EmptyDescription({ className, ...props }: ComponentProps<'p'>) {
  return <p data-slot="empty-description" className={cn('max-w-75 text-small text-fg2', className)} {...props} />
}
