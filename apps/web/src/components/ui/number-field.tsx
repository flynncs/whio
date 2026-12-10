import { NumberField as AriaNumberField, type NumberFieldProps } from 'react-aria-components'
import { Minus, Plus } from 'lucide-react'
import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'
import { Button } from './button'
import { Input, InputGroup, fieldClass } from './field'

/**
 * numbers with − / + steppers. arrow keys step too. set minValue/maxValue from the api's limits.
 *
 * <NumberField minValue={15} maxValue={100}>
 *   <Label>Playlist size</Label>
 *   <NumberFieldInput unit="tracks" />
 * </NumberField>
 */
export function NumberField({ className, ...props }: NumberFieldProps) {
  return <AriaNumberField data-slot="number-field" className={cn(fieldClass, className as string)} {...props} />
}

export function NumberFieldInput({ unit }: { unit?: ReactNode }) {
  return (
    <InputGroup className="px-0.5">
      <Button slot="decrement" size="icon-sm" variant="ghost" aria-label="Less"><Minus /></Button>
      <Input className="text-center font-mono text-num text-fg0" />
      {unit && <span className="font-mono text-cap text-fg3">{unit}</span>}
      <Button slot="increment" size="icon-sm" variant="ghost" aria-label="More"><Plus /></Button>
    </InputGroup>
  )
}
