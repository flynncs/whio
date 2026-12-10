import { OverlayArrow, Tooltip as AriaTooltip, TooltipTrigger as AriaTooltipTrigger, type TooltipProps, type TooltipTriggerComponentProps } from 'react-aria-components'
import { cn } from '@/lib/utils'

/**
 * names an icon-only control and shows its shortcut.
 *
 * <TooltipTrigger>
 *   <Button size="icon" aria-label="Shuffle"><Shuffle /></Button>
 *   <Tooltip>Shuffle <Kbd>s</Kbd></Tooltip>
 * </TooltipTrigger>
 */
export function TooltipTrigger({ delay = 400, closeDelay = 0, ...props }: TooltipTriggerComponentProps) {
  return <AriaTooltipTrigger delay={delay} closeDelay={closeDelay} {...props} />
}

export function Tooltip({ className, offset = 6, children, ...props }: TooltipProps) {
  return (
    <AriaTooltip
      data-slot="tooltip"
      offset={offset}
      className={cn(
        'flex items-center gap-2 rounded-ui border border-line2 bg-s3 px-2 py-1 text-small text-fg entering:animate-in entering:fade-in',
        className as string,
      )}
      {...props}
    >
      {(rp) => (
        <>
          <OverlayArrow className="hidden" />
          {typeof children === 'function' ? children(rp) : children}
        </>
      )}
    </AriaTooltip>
  )
}
