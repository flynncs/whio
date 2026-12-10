import { TextField as AriaTextField, type TextFieldProps } from 'react-aria-components'
import { cn } from '@/lib/utils'
import { fieldClass } from './field'

/** a text value with a label. compose Label, Input or TextArea, FieldDescription, FieldError inside. */
export function TextField({ className, ...props }: TextFieldProps) {
  return <AriaTextField data-slot="text-field" className={cn(fieldClass, className as string)} {...props} />
}
