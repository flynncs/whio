import { UNSTABLE_ToastContent as ToastContent, UNSTABLE_ToastQueue as ToastQueue, UNSTABLE_ToastRegion as ToastRegion, UNSTABLE_Toast as AriaToast, Button as AriaButton } from 'react-aria-components'
// react aria's toast api is still marked unstable; it's wrapped here so only this file changes when it settles.
import { StatusDot, type Tone } from './Badge'
import { IconButton } from './Button'
import './toast.css'
import './button.css'

export interface ToastData { message: string; tone?: Tone; action?: { label: string; onAction: () => void } }

/** one queue for the app. undo whenever an action can be undone. */
export const toasts = new ToastQueue<ToastData>({ maxVisibleToasts: 3 })
export const toast = (t: ToastData, timeout = 5000) => toasts.add(t, { timeout })

export function Toasts() {
  return (
    <ToastRegion queue={toasts} className="w-toasts">
      {({ toast: t }) => (
        <AriaToast toast={t} className="w-toast" data-tone={t.content.tone}>
          <StatusDot tone={t.content.tone ?? 'ok'} />
          <ToastContent className="msg">{t.content.message}</ToastContent>
          {t.content.action && (
            <AriaButton className="w-btn" data-variant="ghost" data-size="sm" onPress={() => { t.content.action?.onAction(); toasts.close(t.key) }}>
              {t.content.action.label}
            </AriaButton>
          )}
          <IconButton slot="close" icon="x" label="Dismiss" size="sm" />
        </AriaToast>
      )}
    </ToastRegion>
  )
}

/** static toast for layouts and stories. */
export function ToastView({ message, tone = 'ok', action }: ToastData) {
  return (
    <div className="w-toast" data-tone={tone} role="status">
      <StatusDot tone={tone} />
      <span className="msg">{message}</span>
      {action && <AriaButton className="w-btn" data-variant="ghost" data-size="sm" onPress={action.onAction}>{action.label}</AriaButton>}
    </div>
  )
}
