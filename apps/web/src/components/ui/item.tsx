import type { ComponentProps } from 'react'
import type { VariantProps } from 'tailwind-variants'
import { cn, tv } from '@/lib/utils'


export const itemVariants = tv({
  base: [
    'flex min-w-0 items-center gap-3 border-b border-s2 px-1 py-1 text-fg1 outline-none',
    'min-h-row-media touch:min-h-row-touch touch:px-4 touch:py-1.5',
    'data-[current]:bg-acc/9 data-[selected]:bg-brand/14 data-[selected]:shadow-[inset_2px_0_0_var(--brand)]',
  ],
  variants: {
    size: { default: '', status: 'min-h-11 touch:min-h-16' },
  },
  defaultVariants: { size: 'default' },
})

/**
 * one row in a list: albums, artists, playlists, connectors, sessions.
 *
 * <Item>
 *   <ItemMedia><Artwork src={...} size={40} /></ItemMedia>
 *   <ItemContent>
 *     <ItemTitle>Kererū</ItemTitle>
 *     <ItemDescription>Mossbank · 2024</ItemDescription>
 *   </ItemContent>
 *   <ItemActions>…</ItemActions>
 * </Item>
 *
 * `data-current` marks the playing item, `data-selected` a selected one.
 */
export function Item({ className, size, ...props }: ComponentProps<'div'> & VariantProps<typeof itemVariants>) {
  return <div data-slot="item" className={itemVariants({ size, className })} {...props} />
}

export function ItemMedia({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="item-media" className={cn('flex shrink-0 items-center', className)} {...props} />
}

export function ItemContent({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="item-content" className={cn('flex min-w-0 flex-1 flex-col', className)} {...props} />
}

export function ItemTitle({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="item-title" className={cn('truncate text-fg in-data-[current]:text-acc', className)} {...props} />
}

/** mono, small. set data-tone="bad" for an error. */
export function ItemDescription({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="item-description" className={cn('truncate font-mono text-cap text-fg3 data-[tone=bad]:text-love', className)} {...props} />
}

export function ItemActions({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="item-actions" className={cn('flex shrink-0 items-center gap-2', className)} {...props} />
}
