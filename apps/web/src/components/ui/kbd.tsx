import type { ComponentProps } from 'react'
import { cn } from '@/lib/utils'

/** a key or shortcut: <Kbd>⌘K</Kbd> */
export function Kbd({ className, ...props }: ComponentProps<'kbd'>) {
  return <kbd data-slot="kbd" className={cn('rounded-ui border border-line2 px-1.25 font-mono text-cap whitespace-nowrap text-fg2', className)} {...props} />
}
