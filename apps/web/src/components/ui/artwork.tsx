import type { ComponentProps } from 'react'
import type { VariantProps } from 'tailwind-variants'
import { cn, tv } from '@/lib/utils'

const artworkVariants = tv({
  base: 'block shrink-0 rounded-ui bg-s2 object-cover',
  variants: {
    size: {
      24: 'size-6', 32: 'size-8', 40: 'size-10', 44: 'size-11', 48: 'size-12', 56: 'size-14', 64: 'size-16',
      120: 'size-30', 200: 'size-50', fill: 'aspect-square w-full',
    },
    shape: { square: '', round: 'rounded-full' },
    lift: { true: 'shadow-[0_18px_40px_rgba(0,0,0,.45)]' },
  },
  defaultVariants: { size: 40, shape: 'square' },
})

/** cover art at a fixed size. `shape="round"` for artists and people. decorative by default (alt=""). */
export function Artwork({ className, size, shape, lift, alt = '', ...props }: ComponentProps<'img'> & VariantProps<typeof artworkVariants>) {
  return <img data-slot="artwork" alt={alt} loading="lazy" className={artworkVariants({ size, shape, lift, className })} {...props} />
}

/** four covers in a square, for playlists without their own art. size it with className. */
export function Mosaic({ className, srcs, ...props }: ComponentProps<'div'> & { srcs: string[] }) {
  return (
    <div data-slot="mosaic" aria-hidden className={cn('grid shrink-0 grid-cols-2 overflow-hidden rounded-ui', className)} {...props}>
      {srcs.slice(0, 4).map((s, i) => <img key={i} src={s} alt="" className="aspect-square w-full object-cover" />)}
    </div>
  )
}
