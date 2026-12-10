import { ToggleButton, ToggleButtonGroup, type ToggleButtonGroupProps, type ToggleButtonProps } from 'react-aria-components'
import type { ComponentProps } from 'react'
import { cn } from '@/lib/utils'

/**
 * filters you pick from: library scopes, log levels, download states.
 * 26px, 32 on touch. `data-scroll` keeps one sideways-scrolling row (phones).
 *
 * <ChipGroup aria-label="Levels" selectionMode="multiple">
 *   <Chip id="warn">warn <ChipCount>2</ChipCount></Chip>
 * </ChipGroup>
 */
export function ChipGroup({ className, selectionMode = 'single', ...props }: ToggleButtonGroupProps & { 'data-scroll'?: boolean }) {
  return (
    <ToggleButtonGroup
      data-slot="chip-group"
      selectionMode={selectionMode}
      disallowEmptySelection={selectionMode === 'single'}
      className={cn('flex flex-wrap items-center gap-1.5 data-scroll:flex-nowrap data-scroll:overflow-x-auto data-scroll:[scrollbar-width:none]', className as string)}
      {...props}
    />
  )
}

export function Chip({ className, ...props }: ToggleButtonProps) {
  return (
    <ToggleButton
      data-slot="chip"
      className={cn(
        'group/chip inline-flex h-chip shrink-0 cursor-default items-center gap-1.5 rounded-ui border border-line2 px-2.5 font-mono text-num whitespace-nowrap text-fg1 outline-none touch:px-3',
        'hovered:bg-s2 selected:border-brand selected:bg-brand/14 selected:text-fg0 focus-visible:ring-1 focus-visible:ring-brand',
        className as string,
      )}
      {...props}
    />
  )
}

export function ChipCount({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="chip-count" className={cn('text-fg3 group-selected/chip:text-brand', className)} {...props} />
}
