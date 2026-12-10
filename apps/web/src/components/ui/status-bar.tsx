import type { ComponentProps } from 'react'
import { cn } from '@/lib/utils'

/**
 * the bottom line on desktop: context on the left, the shortcuts that matter here on the right. hidden on touch.
 *
 * <StatusBar>
 *   <StatusBarItem>18,204 tracks</StatusBarItem>
 *   <StatusBarKeys>
 *     <StatusBarKey keys="space">play</StatusBarKey>
 *   </StatusBarKeys>
 * </StatusBar>
 */
export function StatusBar({ className, ...props }: ComponentProps<'footer'>) {
  return (
    <footer
      data-slot="status-bar"
      className={cn('flex h-status flex-none items-center gap-5 overflow-hidden border-t border-s2 px-5 font-mono text-cap whitespace-nowrap text-fg3 touch:hidden', className)}
      {...props}
    />
  )
}

export function StatusBarItem({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="status-bar-item" className={cn('[&_b]:font-normal [&_b]:text-fg1', className)} {...props} />
}

export function StatusBarKeys({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="status-bar-keys" className={cn('ml-auto flex gap-5', className)} {...props} />
}

export function StatusBarKey({ keys, children, className, ...props }: ComponentProps<'span'> & { keys: string }) {
  return (
    <span data-slot="status-bar-key" className={className} {...props}>
      <kbd className="font-mono text-fg1">{keys}</kbd> {children}
    </span>
  )
}
