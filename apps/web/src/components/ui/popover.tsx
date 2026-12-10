import { Popover as AriaPopover, type PopoverProps } from 'react-aria-components'
import { cn } from '@/lib/utils'

/** the floating surface behind menus and selects. the only thing with a shadow. */
export function Popover({ className, offset = 4, ...props }: PopoverProps) {
  return (
    <AriaPopover
      data-slot="popover"
      offset={offset}
      className={cn(
        'min-w-50 rounded-ui border border-line2 bg-s1 p-1 shadow-[0_12px_32px_rgba(0,0,0,.45)] outline-none',
        'entering:animate-in entering:fade-in exiting:animate-out exiting:fade-out',
        className as string,
      )}
      {...props}
    />
  )
}
