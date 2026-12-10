import type { ComponentProps } from 'react'
import {
  Menu as AriaMenu, MenuItem as AriaMenuItem, MenuTrigger as AriaMenuTrigger, Separator,
  type MenuItemProps, type MenuProps, type MenuTriggerProps, type PopoverProps,
} from 'react-aria-components'
import { cn } from '@/lib/utils'
import { Popover } from './popover'

/**
 * secondary actions on a thing. destructive items go last, after a separator, with variant="danger".
 *
 * <MenuTrigger>
 *   <Button size="icon" variant="ghost" aria-label="More"><Ellipsis /></Button>
 *   <MenuPopover>
 *     <Menu onAction={...}>
 *       <MenuItem id="next"><ListMusic />Play next<MenuShortcut>⇧N</MenuShortcut></MenuItem>
 *       <MenuSeparator />
 *       <MenuItem id="remove" variant="danger"><Trash2 />Remove</MenuItem>
 *     </Menu>
 *   </MenuPopover>
 * </MenuTrigger>
 */
export function MenuTrigger(props: MenuTriggerProps) {
  return <AriaMenuTrigger {...props} />
}

export function MenuPopover({ placement = 'bottom end', ...props }: PopoverProps) {
  return <Popover placement={placement} {...props} />
}

export function Menu<T extends object>({ className, ...props }: MenuProps<T>) {
  return <AriaMenu data-slot="menu" className={cn('flex flex-col outline-none', className as string)} {...props} />
}

export const menuItemClass = [
  'flex h-7.5 cursor-default items-center gap-2.5 rounded-ui px-2 text-fg outline-none touch:h-11',
  'focused:bg-s3 disabled:text-fg3 [&>svg]:size-3.5 [&>svg]:shrink-0',
]

export function MenuItem({ className, variant, ...props }: MenuItemProps & { variant?: 'danger' }) {
  return (
    <AriaMenuItem
      data-slot="menu-item"
      className={cn(menuItemClass, variant === 'danger' && 'text-love', className as string)}
      {...props}
    />
  )
}

export function MenuShortcut({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="menu-shortcut" className={cn('ml-auto font-mono text-cap text-fg3', className)} {...props} />
}

export function MenuSeparator({ className }: { className?: string }) {
  return <Separator data-slot="menu-separator" className={cn('my-1 h-px border-0 bg-line', className)} />
}
