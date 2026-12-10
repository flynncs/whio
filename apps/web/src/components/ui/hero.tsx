import type { ComponentProps } from 'react'
import { cn } from '@/lib/utils'

/**
 * album, playlist and artist header: art, eyebrow, title, byline, actions, facts. centred on touch.
 *
 * <Hero>
 *   <HeroArt><Artwork src={...} size={200} lift /></HeroArt>
 *   <HeroContent>
 *     <HeroEyebrow>album · 2024</HeroEyebrow>
 *     <HeroTitle>Kererū</HeroTitle>
 *     <HeroByline><Artwork size={24} shape="round" /><Link href="/artist/1">Mossbank</Link></HeroByline>
 *     <HeroActions>…</HeroActions>
 *   </HeroContent>
 *   <Facts>…</Facts>   (hidden on touch)
 * </Hero>
 */
export function Hero({ className, ...props }: ComponentProps<'div'>) {
  return (
    <div
      data-slot="hero"
      className={cn(
        'flex items-end gap-7 px-7 pt-7 pb-5.5 [&>[data-slot=facts]]:flex-none [&>[data-slot=facts]]:self-end [&>[data-slot=facts]]:pl-4',
        'touch:flex-col touch:items-center touch:gap-2.5 touch:px-4 touch:pt-1 touch:pb-4 touch:text-center touch:[&>[data-slot=facts]]:hidden',
        className,
      )}
      {...props}
    />
  )
}

export function HeroArt({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="hero-art" className={cn('flex-none', className)} {...props} />
}

export function HeroContent({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="hero-content" className={cn('flex min-w-0 flex-1 flex-col gap-2 touch:w-full touch:items-center', className)} {...props} />
}

export function HeroEyebrow({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="hero-eyebrow" className={cn('font-mono text-cap text-acc', className)} {...props} />
}

export function HeroTitle({ className, ...props }: ComponentProps<'h1'>) {
  return <h1 data-slot="hero-title" className={cn('text-h1 text-fg0 touch:text-h2', className)} {...props} />
}

export function HeroByline({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="hero-byline" className={cn('flex items-center gap-2 text-[16px] text-fg', className)} {...props} />
}

/** buttons in a row; on touch text buttons share the width and icon buttons stay square. */
export function HeroActions({ className, ...props }: ComponentProps<'div'>) {
  return (
    <div
      data-slot="hero-actions"
      className={cn('mt-2.5 flex flex-wrap gap-2 touch:w-full touch:flex-nowrap touch:[&>:not([aria-label])]:flex-1', className)}
      {...props}
    />
  )
}
