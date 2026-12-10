import type { ReactNode } from 'react'
import {
  FieldError, Group, Input, Label, NumberField as AriaNumberField, SearchField as AriaSearchField, Text, TextArea, TextField as AriaTextField,
  type NumberFieldProps as AriaNumberFieldProps,
  type SearchFieldProps as AriaSearchFieldProps, type TextFieldProps as AriaTextFieldProps,
} from 'react-aria-components'
import { Icon } from '../icon'
import { Kbd } from './Kbd'
import { IconButton } from './Button'
import './field.css'

export interface TextFieldProps extends Omit<AriaTextFieldProps, 'className'> {
  label?: string
  hint?: string
  error?: string
  placeholder?: string
  mono?: boolean
  /** trailing content inside the input, e.g. a copy button */
  trailing?: ReactNode
  /** a multi-line box this many rows tall. for notes and prompts, never for single values. */
  rows?: number
}

/** label above in mono. errors replace the hint and never shift layout. */
export function TextField({ label, hint, error, placeholder, mono, trailing, rows, ...rest }: TextFieldProps) {
  return (
    <AriaTextField className="w-field" isInvalid={!!error || rest.isInvalid} {...rest}>
      {label && <Label className="w-label">{label}</Label>}
      <div className="w-input" data-mono={mono || undefined} data-multiline={rows ? true : undefined}>
        {rows ? <TextArea placeholder={placeholder} rows={rows} /> : <Input placeholder={placeholder} />}
        {trailing}
      </div>
      {error ? <FieldError className="w-error">{error}</FieldError> : hint && <Text slot="description" className="w-hint">{hint}</Text>}
    </AriaTextField>
  )
}

export interface NumberFieldProps extends Omit<AriaNumberFieldProps, 'className'> {
  label: string
  hint?: string
  error?: string
  /** unit after the number, e.g. "tracks" */
  unit?: string
}

/** whole or decimal numbers with − / + steppers. arrow keys step too. */
export function NumberField({ label, hint, error, unit, ...rest }: NumberFieldProps) {
  return (
    <AriaNumberField className="w-field" isInvalid={!!error || rest.isInvalid} {...rest}>
      <Label className="w-label">{label}</Label>
      <Group className="w-input w-number">
        <IconButton slot="decrement" icon="minus" label="Less" size="sm" />
        <Input />
        {unit && <span className="w-cap">{unit}</span>}
        <IconButton slot="increment" icon="plus" label="More" size="sm" />
      </Group>
      {error ? <FieldError className="w-error">{error}</FieldError> : hint && <Text slot="description" className="w-hint">{hint}</Text>}
    </AriaNumberField>
  )
}

export interface SearchFieldProps extends Omit<AriaSearchFieldProps, 'className'> {
  label?: string
  placeholder?: string
  /** shortcut hint shown when empty, e.g. "/" */
  shortcut?: string
  /** trailing note, e.g. which sources are searched */
  scope?: string
  size?: 'md' | 'lg'
}

export function SearchField({ label, placeholder = 'Search', shortcut, scope, size = 'md', ...rest }: SearchFieldProps) {
  return (
    <AriaSearchField className="w-field w-search" aria-label={label ?? placeholder} {...rest}>
      {({ isEmpty }) => (
        <>
          {label && <Label className="w-label">{label}</Label>}
          <div className="w-input" data-size={size}>
            <Icon name="search" />
            <Input placeholder={placeholder} />
            {scope && <span className="w-cap">{scope}</span>}
            {isEmpty ? shortcut && <Kbd>{shortcut}</Kbd> : <IconButton size="sm" icon="x" label="Clear search" />}
          </div>
        </>
      )}
    </AriaSearchField>
  )
}
