import type { Key } from 'react-aria-components'
import { ToggleButton, ToggleButtonGroup } from 'react-aria-components'
import './chip.css'

export interface ChipItem { id: Key; label: string; count?: number | string }

export interface ChipGroupProps {
  items: ChipItem[]
  selectionMode?: 'single' | 'multiple'
  selectedKeys?: Iterable<Key>
  defaultSelectedKeys?: Iterable<Key>
  onSelectionChange?: (keys: Set<Key>) => void
  /** one row that scrolls sideways, for phones */
  scroll?: boolean
  'aria-label': string
}

/** filters you pick from. same height as a small button; 32 on touch. */
export function ChipGroup({ items, selectionMode = 'single', scroll, ...rest }: ChipGroupProps) {
  return (
    <ToggleButtonGroup
      className="w-chips"
      data-scroll={scroll || undefined}
      selectionMode={selectionMode}
      disallowEmptySelection={selectionMode === 'single'}
      {...rest}
    >
      {items.map((c) => (
        <ToggleButton key={c.id} id={c.id} className="w-chip">
          {c.label}
          {c.count !== undefined && <span className="n">{c.count}</span>}
        </ToggleButton>
      ))}
    </ToggleButtonGroup>
  )
}
