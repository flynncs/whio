import type { ComponentProps } from 'react'
import { cn } from '@/lib/utils'

/**
 * mono log lines. wraps to two lines on touch.
 *
 * <Log aria-label="whio-api">
 *   <LogLine level="warn" data-selected>
 *     <LogTime>14:02:11</LogTime>
 *     <LogLevel>warn</LogLevel>
 *     <LogSource>lidarr</LogSource>
 *     <LogMessage>…</LogMessage>
 *   </LogLine>
 * </Log>
 */
export function Log({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="log" role="log" className={cn('min-h-0 overflow-auto font-mono text-num/6', className)} {...props} />
}

export function LogLine({ className, level, ...props }: ComponentProps<'div'> & { level: 'info' | 'ok' | 'warn' | 'err' }) {
  return (
    <div
      data-slot="log-line"
      data-level={level}
      className={cn(
        'group/ln flex gap-2 px-4 whitespace-nowrap data-[selected]:bg-brand/12 data-[selected]:shadow-[inset_2px_0_0_var(--brand)]',
        'touch:flex-wrap touch:gap-x-2 touch:gap-y-0 touch:border-b touch:border-s2 touch:py-1.75 touch:leading-4.5 touch:whitespace-normal',
        className,
      )}
      {...props}
    />
  )
}

export function LogTime({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="log-time" className={cn('text-line2', className)} {...props} />
}

export function LogLevel({ className, ...props }: ComponentProps<'span'>) {
  return (
    <span
      data-slot="log-level"
      className={cn('w-9 text-fg3 group-data-[level=err]/ln:text-love group-data-[level=ok]/ln:text-ok group-data-[level=warn]/ln:text-warn', className)}
      {...props}
    />
  )
}

export function LogSource({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="log-source" className={cn('w-19 text-fg1', className)} {...props} />
}

export function LogMessage({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="log-message" className={cn('truncate text-fg2 touch:basis-full touch:whitespace-normal', className)} {...props} />
}
