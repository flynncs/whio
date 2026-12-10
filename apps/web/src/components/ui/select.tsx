import {
  Button as AriaButton, ListBox, ListBoxItem, Select as AriaSelect, SelectValue as AriaSelectValue,
  type ButtonProps, type ListBoxItemProps, type ListBoxProps, type PopoverProps, type SelectProps, type SelectValueProps,
} from 'react-aria-components'
import { Check, ChevronDown } from 'lucide-react'
import { cn } from '@/lib/utils'
import { fieldClass } from './field'
import { menuItemClass } from './menu'
import { Popover } from './popover'

/**
 * one value from a list, in a form.
 *
 * <Select defaultSelectedKey="opus160">
 *   <Label>Transcode</Label>
 *   <SelectTrigger />
 *   <SelectPopover>
 *     <SelectList>
 *       <SelectItem id="orig">Original</SelectItem>
 *       <SelectItem id="opus160">Opus 160k</SelectItem>
 *     </SelectList>
 *   </SelectPopover>
 * </Select>
 */
export function Select<T extends object>({ className, ...props }: SelectProps<T>) {
  return <AriaSelect data-slot="select" className={cn(fieldClass, className as string)} {...props} />
}

/** the closed box: the chosen value and a chevron. */
export function SelectTrigger({ className, children, ...props }: ButtonProps) {
  return (
    <AriaButton
      data-slot="select-trigger"
      className={cn('flex h-ctl-md w-full cursor-default items-center gap-2 rounded-ui border border-line2 bg-bg0 px-2.5 text-left text-fg outline-none focus-visible:ring-1 focus-visible:ring-brand group-invalid/field:border-love', className as string)}
      {...props}
    >
      {(rp) => (
        <>
          {children ? (typeof children === 'function' ? children(rp) : children) : <SelectValue />}
          <ChevronDown className="ml-auto size-4 text-fg2" />
        </>
      )}
    </AriaButton>
  )
}

export function SelectValue<T extends object>({ className, ...props }: SelectValueProps<T>) {
  return <AriaSelectValue data-slot="select-value" className={cn('flex-1 truncate placeholder-shown:text-fg3', className as string)} {...props} />
}

export function SelectPopover({ className, ...props }: PopoverProps) {
  return <Popover className={cn('min-w-(--trigger-width)', className as string)} {...props} />
}

export function SelectList<T extends object>({ className, ...props }: ListBoxProps<T>) {
  return <ListBox data-slot="select-list" className={cn('flex flex-col outline-none', className as string)} {...props} />
}

export function SelectItem({ className, children, ...props }: ListBoxItemProps) {
  return (
    <ListBoxItem data-slot="select-item" className={cn(menuItemClass, className as string)} textValue={typeof children === 'string' ? children : undefined} {...props}>
      {(rp) => (
        <>
          <span className="w-3.5 text-brand">{rp.isSelected && <Check />}</span>
          {typeof children === 'function' ? children(rp) : children}
        </>
      )}
    </ListBoxItem>
  )
}
