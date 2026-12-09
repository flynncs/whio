import type { ReactElement, ReactNode } from 'react'
import { Dialog as AriaDialog, DialogTrigger, Heading, Modal, ModalOverlay } from 'react-aria-components'
import { useDensity } from '../density'
import { IconButton } from './Button'
import './dialog.css'

export interface DialogProps {
  title: string
  children: ReactNode
  /** footer actions; primary goes last */
  actions?: ReactNode | ((close: () => void) => ReactNode)
  trigger?: ReactElement
  isOpen?: boolean
  onOpenChange?: (open: boolean) => void
  defaultOpen?: boolean
}

/** centred on desktop, a bottom sheet on touch. esc and × both close. */
export function Dialog({ title, children, actions, trigger, isOpen, onOpenChange, defaultOpen }: DialogProps) {
  const sheet = useDensity() === 'touch'
  const body = (
    <ModalOverlay className="w-overlay" data-sheet={sheet || undefined} isDismissable isOpen={trigger ? undefined : isOpen} onOpenChange={trigger ? undefined : onOpenChange} defaultOpen={trigger ? undefined : defaultOpen}>
      <Modal className="w-modal" data-sheet={sheet || undefined}>
        <AriaDialog className="w-dialog">
          {({ close }) => (
            <>
              <header>
                <Heading slot="title">{title}</Heading>
                <IconButton icon="x" label="Close" size="sm" onPress={close} />
              </header>
              <div className="body">{children}</div>
              {actions && <footer>{typeof actions === 'function' ? actions(close) : actions}</footer>}
            </>
          )}
        </AriaDialog>
      </Modal>
    </ModalOverlay>
  )
  if (!trigger) return body
  return (
    <DialogTrigger isOpen={isOpen} onOpenChange={onOpenChange} defaultOpen={defaultOpen}>
      {trigger}
      {body}
    </DialogTrigger>
  )
}
