import type { ComponentProps } from 'react'
import { cn } from '@/lib/utils'

/**
 * full-screen centred state outside the shell: loading, sign in, can't connect.
 * with no children it shows the brand mark only and reads as busy.
 *
 * <Splash>
 *   <SplashBox>
 *     <Pane>…</Pane>
 *   </SplashBox>
 * </Splash>
 */
export function Splash({ className, children, ...props }: ComponentProps<'main'>) {
  return (
    <main
      data-slot="splash"
      aria-busy={children ? undefined : true}
      className={cn('flex min-h-dvh flex-col items-center justify-center gap-7 bg-bg p-6', className)}
      {...props}
    >
      <Brand className="text-[17px] before:size-3" />
      {children}
    </main>
  )
}

export function SplashBox({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="splash-box" className={cn('w-full max-w-105', className)} {...props} />
}

/** the wordmark: a brand square and "whio". */
export function Brand({ className, ...props }: ComponentProps<'span'>) {
  return (
    <span
      data-slot="brand"
      className={cn("flex items-center gap-2 text-[15px] font-semibold tracking-[-0.01em] text-fg0 before:size-2.5 before:bg-brand before:content-['']", className)}
      {...props}
    >
      whio
    </span>
  )
}
