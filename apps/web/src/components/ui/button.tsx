import { Button as AriaButton, type ButtonProps as AriaButtonProps, composeRenderProps } from 'react-aria-components'
import type { VariantProps } from 'tailwind-variants'
import { tv } from '@/lib/utils'

export const buttonVariants = tv({
  base: [
    'inline-flex shrink-0 cursor-default items-center justify-center gap-2 whitespace-nowrap rounded-ui border select-none',
    'outline-none focus-visible:ring-1 focus-visible:ring-brand focus-visible:ring-offset-2 focus-visible:ring-offset-bg',
    'disabled:opacity-40 [&_svg]:shrink-0',
  ],
  variants: {
    variant: {
      default: 'border-line2 text-fg hovered:bg-s2 pressed:bg-s3',
      primary: 'border-acc bg-acc font-semibold text-bg0 hovered:bg-acc/90 pressed:bg-acc/80',
      ghost: 'border-transparent text-fg1 hovered:bg-s2 pressed:bg-s3',
      danger: 'border-love/40 text-love hovered:bg-love/10 pressed:bg-love/15',
    },
    size: {
      sm: 'h-ctl-sm px-2.5 text-small gap-1.5 [&_svg]:size-3.5',
      md: 'h-ctl-md px-3.5 text-body [&_svg]:size-4',
      lg: 'h-ctl-lg px-4.5 text-[15px] [&_svg]:size-4',
      'icon-sm': 'size-ctl-sm [&_svg]:size-3.5',
      icon: 'size-ctl-md [&_svg]:size-4',
      'icon-lg': 'size-ctl-lg [&_svg]:size-5',
    },
  },
  defaultVariants: { variant: 'default', size: 'md' },
})

export type ButtonProps = AriaButtonProps & VariantProps<typeof buttonVariants>

/**
 * every clickable action. one `primary` per view, placed last in its row.
 * icon-only buttons use `size="icon"` and need an `aria-label`; wrap them in a TooltipTrigger.
 */
export function Button({ className, variant, size, ...props }: ButtonProps) {
  return (
    <AriaButton
      data-slot="button"
      className={composeRenderProps(className, (c, rp) => buttonVariants({ ...rp, variant, size, className: c }))}
      {...props}
    />
  )
}
