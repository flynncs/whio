import type { ReactNode } from 'react'
import {
  Checkbox as AriaCheckbox, Label, Radio as AriaRadio, RadioGroup as AriaRadioGroup, Switch as AriaSwitch,
  type CheckboxProps as AriaCheckboxProps, type RadioGroupProps, type SwitchProps as AriaSwitchProps,
} from 'react-aria-components'
import { Icon } from '../icon'
import './toggle.css'

/** inside forms, and for row selection. */
export function Checkbox({ children, ...rest }: Omit<AriaCheckboxProps, 'className' | 'children'> & { children?: ReactNode }) {
  return (
    <AriaCheckbox className="w-check" {...rest}>
      {({ isSelected, isIndeterminate }) => (
        <>
          <span className="box">{isIndeterminate ? <Icon name="listv" size={12} /> : isSelected && <Icon name="check" size={12} />}</span>
          {children}
        </>
      )}
    </AriaCheckbox>
  )
}

/** for settings that apply straight away. */
export function Switch({ children, description, ...rest }: Omit<AriaSwitchProps, 'className' | 'children'> & { children: ReactNode; description?: string }) {
  return (
    <AriaSwitch className="w-switch" {...rest}>
      <span className="txt">
        <span>{children}</span>
        {description && <span className="w-cap">{description}</span>}
      </span>
      <span className="track"><i /></span>
    </AriaSwitch>
  )
}

export function RadioGroup({ label, children, ...rest }: Omit<RadioGroupProps, 'className' | 'children'> & { label: string; children: ReactNode }) {
  return (
    <AriaRadioGroup className="w-radio-group w-field" {...rest}>
      <Label className="w-label">{label}</Label>
      {children}
    </AriaRadioGroup>
  )
}

export function Radio({ value, children }: { value: string; children: ReactNode }) {
  return (
    <AriaRadio className="w-radio" value={value}>
      <span className="ring" />
      {children}
    </AriaRadio>
  )
}
