import type { ReactNode } from 'react'
import { Button as AriaButton, type ButtonProps as AriaButtonProps } from 'react-aria-components'
import { Icon, type IconName } from '../icon'
import { Tooltip } from './Tooltip'
import { cx } from '../cx'
import './button.css'

export type ButtonVariant = 'primary' | 'default' | 'ghost' | 'danger'
export type ButtonSize = 'sm' | 'md' | 'lg'

export interface ButtonProps extends Omit<AriaButtonProps, 'children' | 'className'> {
  variant?: ButtonVariant
  size?: ButtonSize
  icon?: IconName
  /** ghost buttons can be tinted for destructive actions */
  tone?: 'danger'
  full?: boolean
  className?: string
  children?: ReactNode
}

/** one primary per view. sizes: sm 26 · md 32 · lg 40, touch grows them. */
export function Button({ variant = 'default', size = 'md', icon, tone, full, className, children, ...rest }: ButtonProps) {
  const iconSize = size === 'sm' ? 14 : 16
  return (
    <AriaButton
      {...rest}
      className={cx('w-btn', className)}
      data-variant={variant}
      data-size={size}
      data-tone={tone}
      data-full={full || undefined}
    >
      {icon && <Icon name={icon} size={iconSize} />}
      {children}
    </AriaButton>
  )
}

export interface IconButtonProps extends Omit<ButtonProps, 'icon' | 'children'> {
  icon: IconName
  /** required: read by screen readers and shown in the tooltip */
  label: string
  shortcut?: string
}

/** icon-only button. always labelled, always has a tooltip. */
export function IconButton({ icon, label, shortcut, size = 'md', variant = 'ghost', className, ...rest }: IconButtonProps) {
  const iconSize = size === 'sm' ? 14 : size === 'lg' ? 20 : 16
  return (
    <Tooltip label={label} shortcut={shortcut}>
      <AriaButton
        {...rest}
        aria-label={label}
        className={cx('w-btn', className)}
        data-variant={variant}
        data-size={size}
        data-tone={rest.tone}
        data-icon-only
      >
        <Icon name={icon} size={iconSize} />
      </AriaButton>
    </Tooltip>
  )
}
