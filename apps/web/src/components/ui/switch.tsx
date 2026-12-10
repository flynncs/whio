import type { ComponentProps } from 'react'
import { Switch as AriaSwitch, type SwitchProps } from 'react-aria-components'
import { cn } from '@/lib/utils'

/**
 * a setting that applies straight away. label left, switch right.
 *
 * <Switch>
 *   <SwitchLabel>Scrobble to last.fm <SwitchDescription>after half the track</SwitchDescription></SwitchLabel>
 * </Switch>
 */
export function Switch({ className, children, ...props }: SwitchProps) {
  return (
    <AriaSwitch data-slot="switch" className={cn('group/sw flex min-h-6 cursor-default items-center justify-between gap-2.5 text-fg1 outline-none touch:min-h-11', className as string)} {...props}>
      {(rp) => (
        <>
          {typeof children === 'function' ? children(rp) : children}
          <span className="relative h-4 w-7.5 shrink-0 rounded-ui border border-line2 bg-bg0 group-selected/sw:border-brand group-focus-visible/sw:ring-1 group-focus-visible/sw:ring-brand touch:h-5.5 touch:w-10">
            <span className="absolute top-0.5 left-0.5 size-2.5 rounded-ui bg-fg3 transition-[left] group-selected/sw:left-4 group-selected/sw:bg-brand touch:size-4 touch:group-selected/sw:left-5" />
          </span>
        </>
      )}
    </AriaSwitch>
  )
}

export function SwitchLabel({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="switch-label" className={cn('flex flex-col', className)} {...props} />
}

export function SwitchDescription({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="switch-description" className={cn('font-mono text-cap text-fg3', className)} {...props} />
}
