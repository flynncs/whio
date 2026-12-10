import { clsx, type ClassValue } from 'clsx'
import { extendTailwindMerge } from 'tailwind-merge'
import { createTV } from 'tailwind-variants'

// tailwind-merge has to know whio's theme names, or it can't tell `text-cap`
// (a size) from `text-fg3` (a colour) and drops one of them.
const twMergeConfig = {
  extend: {
    theme: {
      color: ['bg0', 'bg', 's1', 's2', 's3', 'line', 'line2', 'fg0', 'fg', 'fg1', 'fg2', 'fg3', 'brand', 'love', 'ok', 'warn', 'acc', 'wash'],
      text: ['h1', 'h2', 'h3', 'body', 'small', 'num', 'cap'],
      spacing: ['ctl-sm', 'ctl-md', 'ctl-lg', 'chip', 'row', 'row-nav', 'row-media', 'row-touch', 'sidebar', 'aside', 'status', 'gutter'],
      radius: ['ui'],
    },
  },
}
const twMerge = extendTailwindMerge(twMergeConfig)

/** merge class names; later tailwind classes win. */
export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}

/** tailwind-variants, merging with whio's theme. use this, not tailwind-variants' own tv. */
export const tv = createTV({ twMerge })
