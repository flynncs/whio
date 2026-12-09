import type { ReactElement, ReactNode } from 'react'
import {
  Button as AriaButton, Label, ListBox, ListBoxItem, Menu as AriaMenu, MenuItem as AriaMenuItem, MenuTrigger,
  Popover, Select as AriaSelect, SelectValue, Separator, type Key, type MenuItemProps as AriaMenuItemProps,
} from 'react-aria-components'
import { Icon, type IconName } from '../icon'
import './menu.css'

/** the only floating surface, with a shadow. opened from a button or a right click. */
export function Menu({ trigger, children, label, onAction }: { trigger: ReactElement; children: ReactNode; label: string; onAction?: (key: Key) => void }) {
  return (
    <MenuTrigger>
      {trigger}
      <Popover className="w-popover" placement="bottom end" offset={4}>
        <AriaMenu className="w-menu" aria-label={label} onAction={onAction}>
          {children}
        </AriaMenu>
      </Popover>
    </MenuTrigger>
  )
}

export interface MenuItemProps extends Omit<AriaMenuItemProps, 'className' | 'children'> {
  icon?: IconName
  shortcut?: string
  tone?: 'danger'
  children: ReactNode
}

export function MenuItem({ icon, shortcut, tone, children, ...rest }: MenuItemProps) {
  return (
    <AriaMenuItem className="w-mi" data-tone={tone} {...rest}>
      {icon && <Icon name={icon} size={14} />}
      <span>{children}</span>
      {shortcut && <span className="w-kbdhint">{shortcut}</span>}
    </AriaMenuItem>
  )
}

export function MenuSeparator() {
  return <Separator className="w-sep" />
}

export interface SelectOption { id: Key; label: string; hint?: string; disabled?: boolean }

export function Select({ label, options, selectedKey, defaultSelectedKey, onSelectionChange }: {
  label: string
  options: SelectOption[]
  selectedKey?: Key
  defaultSelectedKey?: Key
  onSelectionChange?: (key: Key | null) => void
}) {
  return (
    <AriaSelect
      className="w-field"
      selectedKey={selectedKey}
      defaultSelectedKey={defaultSelectedKey}
      onSelectionChange={onSelectionChange}
      disabledKeys={options.filter((o) => o.disabled).map((o) => o.id)}
    >
      <Label className="w-label">{label}</Label>
      <AriaButton className="w-select-btn">
        <SelectValue />
        <Icon name="down" />
      </AriaButton>
      <Popover className="w-popover" offset={4} style={{ minWidth: 'var(--trigger-width)' }}>
        <ListBox className="w-menu" items={options}>
          {(o) => (
            <ListBoxItem id={o.id} className="w-mi" textValue={o.label}>
              {({ isSelected }) => (
                <>
                  <span className="w-check">{isSelected && <Icon name="check" size={14} />}</span>
                  <span>{o.label}</span>
                  {o.hint && <span className="w-kbdhint">{o.hint}</span>}
                </>
              )}
            </ListBoxItem>
          )}
        </ListBox>
      </Popover>
    </AriaSelect>
  )
}
