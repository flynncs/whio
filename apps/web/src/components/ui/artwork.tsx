import { useEffect, useState, type ComponentProps } from 'react'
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

// shown when the art fails to load, so the empty tile (bg-s2) shows instead of a broken image
const blank = 'data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw=='

/** cover art at a fixed size. `shape="round"` for artists and people. decorative by default (alt=""). missing art shows an empty tile. */
export function Artwork({ className, size, shape, lift, alt = '', src, onError, ...props }: ComponentProps<'img'> & VariantProps<typeof artworkVariants>) {
  // 0 = initial load, 1 = waiting to retry once, 2 = retried, 3 = permanently failed for this src
  const [stage, setStage] = useState<{ src: string | undefined; phase: 0 | 1 | 2 | 3 }>({ src, phase: 0 })
  const phase = stage.src === src ? stage.phase : 0

  useEffect(() => {
    if (phase !== 1) return
    const timer = setTimeout(() => setStage({ src, phase: 2 }), 1500)
    return () => clearTimeout(timer)
  }, [phase, src])

  const effectiveSrc = !src || phase === 1 || phase === 3 ? blank : src

  return (
    <img
      data-slot="artwork"
      alt={alt}
      loading="lazy"
      src={effectiveSrc}
      className={artworkVariants({ size, shape, lift, className })}
      onError={(e) => {
        if (!src || phase === 3) return
        setStage({ src, phase: phase === 0 ? 1 : 3 })
        onError?.(e)
      }}
      {...props}
    />
  )
}

/** four covers in a square, for playlists without their own art. size it with className. */
export function Mosaic({ className, srcs, ...props }: ComponentProps<'div'> & { srcs: string[] }) {
  return (
    <div data-slot="mosaic" aria-hidden className={cn('grid shrink-0 grid-cols-2 overflow-hidden rounded-ui bg-s2', className)} {...props}>
      {srcs.slice(0, 4).map((s, i) => (
        <Artwork key={`${i}-${s}`} src={s} size="fill" className="rounded-none" />
      ))}
    </div>
  )
}
