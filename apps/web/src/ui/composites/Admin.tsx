import type { CSSProperties, ReactNode } from 'react'
import { Icon, type IconName } from '../icon'
import { Button, IconButton } from '../primitives/Button'
import { TextField } from '../primitives/TextField'
import { Kbd } from '../primitives/Kbd'
import './misc.css'

export interface Stat { label: string; value: ReactNode; detail?: ReactNode; tone?: 'ok' | 'bad' }

/** one row of numbers split by hairlines. value in sans, label and delta in mono. 2×n on touch. */
export function StatStrip({ stats }: { stats: Stat[] }) {
  return (
    <div className="w-stats" style={{ '--cols': stats.length } as CSSProperties}>
      {stats.map((s) => (
        <div className="w-stat" key={s.label}>
          <span className="w-cap">{s.label}</span>
          <span className="v">{s.value}</span>
          {s.detail && <span className="w-cap d" data-tone={s.tone}>{s.detail}</span>}
        </div>
      ))}
    </div>
  )
}

export interface BulkAction { id: string; label: string; icon: IconName; tone?: 'danger'; onPress?: () => void }

/** replaces the toolbar while rows are selected. small ghost actions in one bar. */
export function SelectionBar({ count, actions, onClear, hint }: { count: number; actions: BulkAction[]; onClear: () => void; hint?: string }) {
  return (
    <div className="w-selbar" role="toolbar" aria-label={`${count} selected`}>
      <span className="cnt">{count} selected</span>
      {actions.map((a) => <Button key={a.id} size="sm" variant="ghost" tone={a.tone} icon={a.icon} onPress={a.onPress}>{a.label}</Button>)}
      {hint && <span className="hint w-cap">{hint}</span>}
      <IconButton icon="x" label="Clear selection" size="sm" onPress={onClear} shortcut="esc" className={hint ? undefined : 'push'} />
    </div>
  )
}

/** the touch form of SelectionBar: a bottom bar of icon + label buttons. */
export function ActionBar({ actions }: { actions: BulkAction[] }) {
  return (
    <div className="w-actbar" role="toolbar">
      {actions.map((a) => (
        <button key={a.id} data-tone={a.tone} onClick={a.onPress}><Icon name={a.icon} size={20} />{a.label.toLowerCase()}</button>
      ))}
    </div>
  )
}

/** facade passwords: shown once after create or rotate, with copy. */
export function SecretReveal({ username, secret, onCopy }: { username: string; secret: string; onCopy?: (what: 'username' | 'secret') => void }) {
  const copy = (what: 'username' | 'secret') => <Button size="sm" variant="ghost" icon="copy" onPress={() => onCopy?.(what)}>Copy</Button>
  return (
    <div className="w-secret">
      <TextField label="username" value={username} isReadOnly mono trailing={copy('username')} />
      <TextField label="password · shown once" value={secret} isReadOnly mono trailing={copy('secret')} />
      <p className="note">Copy it into the app now. You won't see it again. If you lose it, rotate it and you'll get a new one.</p>
    </div>
  )
}

export interface LogEntry { id: string; at: string; level: 'info' | 'ok' | 'warn' | 'err'; source?: string; message: string }

/** mono log lines. follows the tail until you scroll up. wraps to two lines on touch. */
export function LogView({ entries, selectedId, showSource = true, label = 'Logs' }: { entries: LogEntry[]; selectedId?: string; showSource?: boolean; label?: string }) {
  return (
    <div className="w-logs" role="log" aria-label={label}>
      {entries.map((e) => (
        <div className="ln" key={e.id} data-level={e.level} data-selected={e.id === selectedId || undefined}>
          <span className="ts">{e.at}</span>
          <span className="lv">{e.level}</span>
          {showSource && e.source && <span className="src">{e.source}</span>}
          <span className="msg">{e.message}</span>
        </div>
      ))}
    </div>
  )
}

/** icon, one line, one sentence, one action. */
export function EmptyState({ icon, title, body, action }: { icon: IconName; title: string; body: string; action?: ReactNode }) {
  return (
    <div className="w-empty">
      <Icon name={icon} size={24} />
      <h3 className="w-h3">{title}</h3>
      <p>{body}</p>
      {action}
    </div>
  )
}

/** the bottom line on desktop: context left, the shortcuts that matter here on the right. hidden on touch. */
export function StatusBar({ children, keys }: { children?: ReactNode; keys: Array<[string, string]> }) {
  return (
    <div className="w-statusbar">
      <span>{children}</span>
      <span className="keys">{keys.map(([k, l]) => <span key={k}><b>{k}</b> {l}</span>)}</span>
    </div>
  )
}

/** label/value facts in mono, e.g. album stats or job details. */
export function Facts({ items }: { items: Array<[string, ReactNode]> }) {
  return (
    <dl className="w-facts">
      {items.map(([k, v]) => <div key={k} style={{ display: 'contents' }}><dt>{k}</dt><dd>{v}</dd></div>)}
    </dl>
  )
}

export { Kbd }
