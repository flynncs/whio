import { Link as AriaLink, type LinkProps } from 'react-aria-components'
import { cn } from '@/lib/utils'

/**
 * every link. a real <a>; client-side navigation comes from the RouterProvider the app puts at the root.
 * unstyled apart from focus: style it where it's used.
 */
export function Link({ className, ...props }: LinkProps) {
  return (
    <AriaLink
      data-slot="link"
      className={cn('cursor-default outline-none focus-visible:ring-1 focus-visible:ring-brand', className as string)}
      {...props}
    />
  )
}

/** the app puts this at the root with its router's navigate, so every Link and SidebarItem navigates client side. */
export { RouterProvider } from 'react-aria-components'
