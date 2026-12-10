import type { ComponentProps } from 'react'
import type { VariantProps } from 'tailwind-variants'
import { cn, tv } from '@/lib/utils'
import { Button, type ButtonProps } from './button'

/**
 * an album, playlist or artist tile. hover shows the play button.
 *
 * <CardGrid>
 *   <Card>
 *     <CardMedia>
 *       <Link href="/album/1" aria-label="Kererū"><Artwork src={...} size="fill" /></Link>
 *       <CardPlay aria-label="Play Kererū" onPress={...}><Play /></CardPlay>
 *     </CardMedia>
 *     <CardTitle><Link href="/album/1">Kererū</Link></CardTitle>
 *     <CardDescription>Mossbank · 2024</CardDescription>
 *   </Card>
 * </CardGrid>
 */
export function Card({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="card" className={cn('group/card flex min-w-0 flex-col text-fg1', className)} {...props} />
}

export function CardMedia({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="card-media" className={cn('relative mb-2 [&_a]:block [&_a]:rounded-ui', className)} {...props} />
}

/** the play button over the art. hidden until hover or focus; never on touch. */
export function CardPlay({ className, ...props }: ButtonProps) {
  return (
    <Button
      data-slot="card-play"
      variant="primary"
      size="icon"
      className={cn(
        'absolute right-2 bottom-2 opacity-0 group-hover/card:opacity-100 group-focus-within/card:opacity-100 touch:hidden [&_svg]:fill-current',
        className as string,
      )}
      {...props}
    />
  )
}

export function CardTitle({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="card-title" className={cn('truncate text-fg', className)} {...props} />
}

export function CardDescription({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="card-description" className={cn('truncate font-mono text-cap text-fg3', className)} {...props} />
}

const cardGridVariants = tv({
  base: 'grid gap-4',
  variants: {
    layout: {
      /** five across on desktop (set grid-cols-* to change), a sideways scrolling row on touch. for shelves on home. */
      row: 'grid-cols-5 touch:flex touch:gap-3 touch:overflow-x-auto touch:px-4 touch:[scrollbar-width:none] touch:*:w-33 touch:*:flex-none',
      /** as many as fit, wrapping. two across on touch. for a whole library. */
      wrap: 'grid-cols-[repeat(auto-fill,minmax(10rem,1fr))] gap-y-5 touch:grid-cols-2 touch:gap-3 touch:px-4',
    },
  },
  defaultVariants: { layout: 'row' },
})

/** tiles in a row (`layout="row"`, the default) or a wrapping grid (`layout="wrap"`). */
export function CardGrid({ className, layout, ...props }: ComponentProps<'div'> & VariantProps<typeof cardGridVariants>) {
  return <div data-slot="card-grid" data-layout={layout ?? 'row'} className={cardGridVariants({ layout, className })} {...props} />
}
