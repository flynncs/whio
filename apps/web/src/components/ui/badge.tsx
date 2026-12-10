import type { ComponentProps } from 'react'
import type { VariantProps } from 'tailwind-variants'
import { cn, tv } from '@/lib/utils'

export const toneVariants = tv({
  base: '',
  variants: {
    tone: {
      neutral: 'border-line2 text-fg2 [--dot:var(--fg3)]',
      ok: 'border-ok/35 text-ok [--dot:var(--ok)]',
      bad: 'border-love/40 text-love [--dot:var(--love)]',
      warn: 'border-warn/40 text-warn [--dot:var(--warn)]',
      accent: 'border-acc/40 text-acc [--dot:var(--brand)]',
    },
  },
  defaultVariants: { tone: 'neutral' },
})
export type Tone = NonNullable<VariantProps<typeof toneVariants>['tone']>

/**
 * short inline status next to text: counts, states, tags. 18px, mono.
 * never clickable, never in a row of buttons (use SelectionBar for "n selected").
 */
export function Badge({ className, tone, ...props }: ComponentProps<'span'> & { tone?: Tone }) {
  return (
    <span
      data-slot="badge"
      className={cn('inline-flex h-4.5 items-center gap-1.5 rounded-ui border px-1.5 align-middle font-mono text-cap whitespace-nowrap', toneVariants({ tone }), className)}
      {...props}
    />
  )
}

/** a 6px square in the tone's colour. pair it with words: status is never colour alone. */
export function StatusDot({ className, tone, ...props }: ComponentProps<'span'> & { tone?: Tone }) {
  return <span data-slot="status-dot" aria-hidden className={cn('inline-block size-1.5 shrink-0 bg-(--dot)', toneVariants({ tone }), className)} {...props} />
}

/** dot plus word, for table cells and rows: <Status tone="ok">connected</Status> */
export function Status({ className, tone, children, ...props }: ComponentProps<'span'> & { tone?: Tone }) {
  return (
    <span data-slot="status" className={cn('inline-flex items-center gap-2 font-mono text-cap text-fg3', tone === 'bad' && 'text-love', className)} {...props}>
      <StatusDot tone={tone} />
      {children}
    </span>
  )
}
