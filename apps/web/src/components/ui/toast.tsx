// react aria's toast api is still marked unstable; it's wrapped here so only this file changes when it settles.
import {
  Button as AriaButton, UNSTABLE_Toast as AriaToast, UNSTABLE_ToastContent as ToastContent,
  UNSTABLE_ToastQueue as ToastQueue, UNSTABLE_ToastRegion as ToastRegion,
} from 'react-aria-components'
import { X } from 'lucide-react'
import { StatusDot, type Tone } from './badge'
import { Button, buttonVariants } from './button'

export interface ToastData { message: string; tone?: Tone; action?: { label: string; onAction: () => void } }

/** one queue for the app. offer undo whenever an action can be undone. */
export const toasts = new ToastQueue<ToastData>({ maxVisibleToasts: 3 })
export const toast = (t: ToastData, timeout = 5000) => toasts.add(t, { timeout })

export const toastClass =
  'flex items-center gap-3 rounded-ui border border-line2 bg-s1 py-2 pr-2 pl-3 shadow-[0_12px_32px_rgba(0,0,0,.4)] outline-none data-[tone=bad]:border-love/45 focus-visible:ring-1 focus-visible:ring-brand entering:animate-in entering:slide-in-from-bottom-4'

/** mount once in the app. bottom right; above the tab bar on touch. */
export function Toaster() {
  return (
    <ToastRegion queue={toasts} className="fixed right-5 bottom-11 z-60 flex w-90 flex-col-reverse gap-2 outline-none touch:inset-x-2 touch:bottom-[calc(132px+env(safe-area-inset-bottom))] touch:w-auto">
      {({ toast: t }) => (
        <AriaToast toast={t} data-tone={t.content.tone} className={toastClass}>
          <StatusDot tone={t.content.tone ?? 'ok'} />
          <ToastContent className="flex-1 text-fg">{t.content.message}</ToastContent>
          {t.content.action && (
            <AriaButton className={buttonVariants({ variant: 'ghost', size: 'sm' })} onPress={() => { t.content.action?.onAction(); toasts.close(t.key) }}>
              {t.content.action.label}
            </AriaButton>
          )}
          <Button slot="close" size="icon-sm" variant="ghost" aria-label="Dismiss"><X /></Button>
        </AriaToast>
      )}
    </ToastRegion>
  )
}
