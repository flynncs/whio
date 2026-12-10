import { Radio as AriaRadio, RadioGroup as AriaRadioGroup, type RadioGroupProps, type RadioProps } from 'react-aria-components'
import { cn } from '@/lib/utils'
import { fieldClass } from './field'

/**
 * one of a few options, all visible (up to 5; more than that, use Select).
 *
 * <RadioGroup defaultValue="album">
 *   <Label>Replay gain</Label>
 *   <Radio value="track">Track</Radio>
 *   <Radio value="album">Album</Radio>
 * </RadioGroup>
 */
export function RadioGroup({ className, ...props }: RadioGroupProps) {
  return <AriaRadioGroup data-slot="radio-group" className={cn(fieldClass, 'gap-1', className as string)} {...props} />
}

export function Radio({ className, children, ...props }: RadioProps) {
  return (
    <AriaRadio data-slot="radio" className={cn('group/radio inline-flex min-h-6 cursor-default items-center gap-2.5 text-fg1 outline-none touch:min-h-11', className as string)} {...props}>
      {(rp) => (
        <>
          <span className="grid size-4 shrink-0 place-items-center rounded-full border border-line2 bg-bg0 group-selected/radio:border-brand group-focus-visible/radio:ring-1 group-focus-visible/radio:ring-brand">
            <span className="size-2 rounded-full bg-brand opacity-0 group-selected/radio:opacity-100" />
          </span>
          {typeof children === 'function' ? children(rp) : children}
        </>
      )}
    </AriaRadio>
  )
}
