import type { ComponentProps } from 'react'
import { Button as AriaButton, Toolbar as AriaToolbar, type ButtonProps, type ToolbarProps } from 'react-aria-components'
import { cn } from '@/lib/utils'

/**
 * replaces a pane's toolbar while rows are selected. small ghost buttons, clear on the right.
 *
 * <SelectionBar aria-label="3 selected">
 *   <SelectionCount>3 selected</SelectionCount>
 *   <Button size="sm" variant="ghost"><ListPlus />Add to queue</Button>
 *   <SelectionHint>shift-click for a range</SelectionHint>
 *   <Button size="icon-sm" aria-label="Clear selection" className="ml-auto"><X /></Button>
 * </SelectionBar>
 */
export function SelectionBar({ className, ...props }: ToolbarProps) {
  return (
    <AriaToolbar
      data-slot="selection-bar"
      className={cn(
        'flex h-11 items-center gap-2 rounded-ui border border-brand/40 bg-brand/10 pr-2 pl-3.5 shadow-[inset_2px_0_0_var(--brand)]',
        className as string,
      )}
      {...props}
    />
  )
}

export function SelectionCount({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="selection-count" className={cn('mr-1.5 font-medium text-fg0', className)} {...props} />
}

export function SelectionHint({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="selection-hint" className={cn('ml-auto font-mono text-cap text-fg3', className)} {...props} />
}

/**
 * the touch form of SelectionBar: a bottom bar of icon-over-label buttons.
 *
 * <ActionBar aria-label="Selected tracks">
 *   <ActionBarButton><ListPlus />queue</ActionBarButton>
 *   <ActionBarButton variant="danger"><Trash2 />remove</ActionBarButton>
 * </ActionBar>
 */
export function ActionBar({ className, ...props }: ToolbarProps) {
  return (
    <AriaToolbar
      data-slot="action-bar"
      className={cn('grid h-16 auto-cols-fr grid-flow-col border-t border-line2 bg-s1 pb-[env(safe-area-inset-bottom,0)]', className as string)}
      {...props}
    />
  )
}

export function ActionBarButton({ className, variant, ...props }: ButtonProps & { variant?: 'default' | 'danger' }) {
  return (
    <AriaButton
      data-slot="action-bar-button"
      className={cn(
        'flex cursor-default flex-col items-center justify-center gap-1 font-mono text-cap text-fg1 outline-none focus-visible:shadow-[inset_0_0_0_1px_var(--brand)] pressed:bg-s2 [&_svg]:size-5',
        variant === 'danger' && 'text-love',
        className as string,
      )}
      {...props}
    />
  )
}
