import type { ComponentProps } from 'react'
import {
  Dialog as AriaDialog, DialogTrigger as AriaDialogTrigger, Heading, Modal as AriaModal, ModalOverlay,
  type DialogProps, type DialogTriggerProps, type HeadingProps, type ModalOverlayProps,
} from 'react-aria-components'
import { X } from 'lucide-react'
import { cn } from '@/lib/utils'
import { useDensity } from '@/lib/density'
import { Button } from './button'

/**
 * confirms and short forms. centred on desktop, a bottom sheet on touch.
 * esc, the scrim and the close button all dismiss. buttons with slot="close" close it too.
 *
 * <DialogTrigger>
 *   <Button>Revoke…</Button>
 *   <Modal>
 *     <Dialog>
 *       <DialogHeader><DialogTitle>Revoke Old tablet?</DialogTitle></DialogHeader>
 *       <DialogBody><p>Apps signed in with it stop working.</p></DialogBody>
 *       <DialogFooter>
 *         <Button variant="ghost" slot="close">Cancel</Button>
 *         <Button variant="danger" onPress={revoke}>Revoke</Button>
 *       </DialogFooter>
 *     </Dialog>
 *   </Modal>
 * </DialogTrigger>
 *
 * controlled: drop the trigger and pass isOpen / onOpenChange to Modal.
 */
export function DialogTrigger(props: DialogTriggerProps) {
  return <AriaDialogTrigger {...props} />
}

export function Modal({ className, isDismissable = true, children, ...props }: ModalOverlayProps) {
  const sheet = useDensity() === 'touch'
  return (
    <ModalOverlay
      data-slot="modal-overlay"
      isDismissable={isDismissable}
      className={cn('fixed inset-0 z-50 grid bg-[rgba(4,6,9,.62)] entering:animate-in entering:fade-in exiting:animate-out exiting:fade-out', sheet ? 'items-end' : 'place-items-center')}
      {...props}
    >
      <AriaModal
        data-slot="modal"
        data-sheet={sheet || undefined}
        className={cn(
          'w-105 max-w-[calc(100vw-32px)] rounded-ui border border-line2 bg-s1 shadow-[0_24px_60px_rgba(0,0,0,.5)] outline-none',
          'data-sheet:max-h-[calc(100dvh-48px)] data-sheet:w-full data-sheet:max-w-none data-sheet:overflow-auto data-sheet:rounded-none data-sheet:border-x-0 data-sheet:border-b-0 data-sheet:pb-[env(safe-area-inset-bottom)]',
          'data-sheet:entering:animate-in data-sheet:entering:slide-in-from-bottom-10',
          className as string,
        )}
      >
        {children}
      </AriaModal>
    </ModalOverlay>
  )
}

export function Dialog({ className, ...props }: DialogProps) {
  return <AriaDialog data-slot="dialog" className={cn('group/dialog flex flex-col outline-none', className)} {...props} />
}

/** title row with a close button. on a sheet, a grab handle sits above it. */
export function DialogHeader({ className, children, ...props }: ComponentProps<'header'>) {
  return (
    <header
      data-slot="dialog-header"
      className={cn(
        'flex flex-wrap items-center gap-2 px-5 pt-4.5 in-data-sheet:pt-1.5',
        'in-data-sheet:before:mx-auto in-data-sheet:before:mt-0.5 in-data-sheet:before:mb-2 in-data-sheet:before:h-1 in-data-sheet:before:max-w-9 in-data-sheet:before:basis-full in-data-sheet:before:bg-line2',
        className,
      )}
      {...props}
    >
      {children}
      <Button slot="close" size="icon-sm" variant="ghost" aria-label="Close"><X /></Button>
    </header>
  )
}

export function DialogTitle({ className, ...props }: HeadingProps) {
  return <Heading data-slot="dialog-title" slot="title" className={cn('m-0 flex-1 text-h3 text-fg0', className)} {...props} />
}

export function DialogBody({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="dialog-body" className={cn('flex flex-col gap-3.5 px-5 py-4 text-fg1 [&_p]:m-0', className)} {...props} />
}

/** actions, cancel first, primary last. stacked full-width on a sheet. */
export function DialogFooter({ className, ...props }: ComponentProps<'footer'>) {
  return (
    <footer
      data-slot="dialog-footer"
      className={cn('flex justify-end gap-2 border-t border-line px-5 py-3 in-data-sheet:flex-col-reverse in-data-sheet:pb-5 in-data-sheet:*:w-full', className)}
      {...props}
    />
  )
}
