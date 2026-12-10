import type { ComponentProps } from 'react'
import {
  FieldError as AriaFieldError, Group, Input as AriaInput, Label as AriaLabel, Text, TextArea as AriaTextArea,
  type FieldErrorProps, type GroupProps, type InputProps, type LabelProps, type TextAreaProps, type TextProps,
} from 'react-aria-components'
import { cn } from '@/lib/utils'

// the pieces every field is made of. compose them inside TextField, SearchField,
// NumberField, Select or RadioGroup:
//
// <TextField>
//   <Label>Server url</Label>
//   <Input className="font-mono" />
//   <FieldDescription>where apps reach whio</FieldDescription>
//   <FieldError />
// </TextField>

export const fieldClass = 'group/field flex min-w-0 flex-col gap-1.5'

/** a mono label above the control. turns red when the field is invalid. */
export function Label({ className, ...props }: LabelProps) {
  return <AriaLabel data-slot="label" className={cn('font-mono text-cap text-fg2 group-invalid/field:text-love', className)} {...props} />
}

export function FieldDescription({ className, ...props }: TextProps) {
  return <Text data-slot="field-description" slot="description" className={cn('font-mono text-cap text-fg3', className)} {...props} />
}

/** shows the validation message. pass children to override it. */
export function FieldError({ className, ...props }: FieldErrorProps) {
  return <AriaFieldError data-slot="field-error" className={cn('font-mono text-cap text-love', className as string)} {...props} />
}

const boxClass = [
  'flex h-ctl-md min-w-0 items-center gap-2 rounded-ui border border-line2 bg-bg0 px-2.5 text-fg',
  'focus-within:border-brand focus-within:ring-1 focus-within:ring-brand group-invalid/field:border-love group-disabled/field:opacity-50',
]

/** a bare text input, styled as a box. */
export function Input({ className, ...props }: InputProps) {
  return (
    <AriaInput
      data-slot="input"
      className={cn(boxClass, 'w-full outline-none placeholder:text-fg3 in-data-[slot=input-group]:h-full in-data-[slot=input-group]:min-w-0 in-data-[slot=input-group]:flex-1 in-data-[slot=input-group]:border-0 in-data-[slot=input-group]:bg-transparent in-data-[slot=input-group]:p-0 in-data-[slot=input-group]:ring-0', className as string)}
      {...props}
    />
  )
}

export function TextArea({ className, ...props }: TextAreaProps) {
  return (
    <AriaTextArea
      data-slot="textarea"
      className={cn(boxClass, 'h-auto min-h-20 w-full resize-y items-start py-2 leading-5 outline-none placeholder:text-fg3', className as string)}
      {...props}
    />
  )
}

/** a box holding an Input plus icons or buttons before and after it. */
export function InputGroup({ className, ...props }: GroupProps) {
  return <Group data-slot="input-group" className={cn(boxClass, '[&>svg]:size-4 [&>svg]:shrink-0 [&>svg]:text-fg2', className as string)} {...props} />
}

/** small mono text inside an InputGroup, e.g. a unit or scope. */
export function InputAddon({ className, ...props }: ComponentProps<'span'>) {
  return <span data-slot="input-addon" className={cn('shrink-0 font-mono text-cap text-fg3', className)} {...props} />
}
