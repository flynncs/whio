import type { ComponentProps } from 'react'
import { Button as AriaButton, type ButtonProps as AriaButtonProps } from 'react-aria-components'
import type { VariantProps } from 'tailwind-variants'
import { cn, tv } from '@/lib/utils'


const paneVariants = tv({
  base: 'group/pane relative flex min-w-0 flex-col rounded-ui border border-line touch:rounded-none touch:border-x-0 touch:border-b-0',
  variants: {
    tone: {
      default: '',
      accent: 'border-brand/50',
      bad: 'border-love/40',
    },
    surface: {
      default: '',
      well: 'bg-bg0',
      wash: 'bg-linear-to-b from-wash to-bg to-[320px]',
    },
  },
  defaultVariants: { tone: 'default', surface: 'default' },
})

/**
 * the hairline box every screen is built from. a mono label sits on its top line.
 * on touch it becomes a full-bleed section with only the top line.
 *
 * <Pane>
 *   <PaneLabel>recently added</PaneLabel>
 *   <PaneAction onPress={...}>see all</PaneAction>
 *   <PaneContent>…</PaneContent>
 * </Pane>
 */
export function Pane({ className, tone, surface, ...props }: ComponentProps<'section'> & VariantProps<typeof paneVariants>) {
  return <section data-slot="pane" data-tone={tone} className={paneVariants({ tone, surface, className })} {...props} />
}

/** the mono label on the pane's top line. put tabs inside it for tabbed panes. */
export function PaneLabel({ className, ...props }: ComponentProps<'div'>) {
  return (
    <div
      data-slot="pane-label"
      className={cn(
        'absolute -top-2.25 left-3.5 z-1 flex gap-3.5 bg-bg px-1.5 font-mono text-cap whitespace-nowrap text-fg3 touch:left-4',
        'group-data-[tone=accent]/pane:text-brand group-data-[tone=bad]/pane:text-love',
        className,
      )}
      {...props}
    />
  )
}

/** one text action on the top line, right side. */
export function PaneAction({ className, ...props }: AriaButtonProps) {
  return (
    <AriaButton
      data-slot="pane-action"
      className={cn('absolute -top-2.25 right-3.5 z-1 cursor-default bg-bg px-1.5 font-mono text-cap text-acc outline-none focus-visible:ring-1 focus-visible:ring-brand touch:right-4', className as string)}
      {...props}
    />
  )
}

/** the pane body. rows and tables inside go edge to edge on touch; other content keeps a margin. */
export function PaneContent({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="pane-content" className={cn('flex min-h-0 flex-1 flex-col px-5 py-4 touch:px-0 touch:pt-3.5 touch:pb-0', className)} {...props} />
}
