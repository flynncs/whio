import { Checkbox as AriaCheckbox, type CheckboxProps } from 'react-aria-components'
import { Check, Minus } from 'lucide-react'
import { cn } from '@/lib/utils'

/** in forms, and for row selection (slot="selection" inside tables and lists). */
export function Checkbox({ className, children, ...props }: CheckboxProps) {
  return (
    <AriaCheckbox data-slot="checkbox" className={cn('group/cb inline-flex min-h-6 cursor-default items-center gap-2.5 text-fg1 outline-none touch:min-h-11', className as string)} {...props}>
      {(rp) => (
        <>
          <span className="grid size-4 shrink-0 place-items-center rounded-ui border border-line2 bg-bg0 text-bg0 group-selected/cb:border-brand group-selected/cb:bg-brand group-indeterminate/cb:border-brand group-indeterminate/cb:bg-brand group-focus-visible/cb:ring-1 group-focus-visible/cb:ring-brand touch:size-5 [&>svg]:size-3">
            {rp.isIndeterminate ? <Minus /> : rp.isSelected && <Check strokeWidth={3} />}
          </span>
          {typeof children === 'function' ? children(rp) : children}
        </>
      )}
    </AriaCheckbox>
  )
}
