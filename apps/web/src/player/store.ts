// the player's state, outside react so the audio engine and any component can read it.
import { useSyncExternalStore } from 'react'
import type { Track } from '@api/media'

export type Repeat = 'off' | 'all' | 'one'

export interface PlayerState {
  queue: Track[]
  /** the queue before shuffle, to put back when shuffle goes off */
  unshuffled?: Track[]
  index: number
  playing: boolean
  buffering: boolean
  /** seconds */
  position: number
  /** seconds; from the track until the audio knows */
  duration: number
  /** 0 to 1 */
  volume: number
  shuffle: boolean
  repeat: Repeat
  error?: string
}

let state: PlayerState = {
  queue: [],
  index: 0,
  playing: false,
  buffering: false,
  position: 0,
  duration: 0,
  volume: Number(localStorage.getItem('whio.volume') ?? 0.8),
  shuffle: false,
  repeat: 'off',
}

const listeners = new Set<() => void>()

export const getState = () => state

export function setState(patch: Partial<PlayerState>) {
  state = { ...state, ...patch }
  listeners.forEach((l) => l())
}

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/** read part of the player. re-renders when that part changes. */
export function usePlayer<T>(select: (s: PlayerState) => T): T {
  return useSyncExternalStore(subscribe, () => select(state))
}

export const currentTrack = (s: PlayerState): Track | undefined => s.queue[s.index]
