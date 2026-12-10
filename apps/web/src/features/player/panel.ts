// whether the desktop side pane is open. remembered across visits.
import { useSyncExternalStore } from 'react'

const KEY = 'whio.player-pane'
let open = localStorage.getItem(KEY) !== 'closed'
const listeners = new Set<() => void>()

function set(next: boolean) {
  open = next
  localStorage.setItem(KEY, next ? 'open' : 'closed')
  listeners.forEach((l) => l())
}

export const panel = { open: () => set(true), close: () => set(false) }

export const usePanelOpen = () =>
  useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l) }, () => open)
