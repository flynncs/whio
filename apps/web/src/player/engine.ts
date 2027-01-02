// plays the queue through one <audio>: hls via hls.js where media source exists, native hls on safari,
// the plain stream otherwise. reports playback to the server, which records the listen, and saves
// the queue so another device can pick it up.
import type Hls from 'hls.js'
import { api, unwrap } from '@api/client'
import { artistLine, artworkUrl, hlsUrl, streamUrl, type Track } from '@api/media'
import { currentTrack, getState, setState, type Repeat } from './store'

const CLIENT = 'whio-web'
const REPORT_EVERY_MS = 30_000

const audio = typeof Audio === 'undefined' ? undefined : new Audio()
let hls: Hls | undefined
let loadedId: string | undefined
let lastReport = 0

async function attach(track: Track) {
  if (!audio) return
  hls?.destroy()
  hls = undefined
  loadedId = track.id
  const { default: Hls } = await import('hls.js')
  if (loadedId !== track.id) return
  if (Hls.isSupported()) {
    hls = new Hls({ xhrSetup: (xhr) => { xhr.withCredentials = true } })
    hls.on(Hls.Events.ERROR, (_, data) => {
      if (data.fatal) fail(track, data.details)
    })
    hls.loadSource(hlsUrl(track.id))
    hls.attachMedia(audio)
  } else if (audio.canPlayType('application/vnd.apple.mpegurl')) {
    audio.src = hlsUrl(track.id)
  } else {
    audio.src = streamUrl(track.id)
  }
}

function fail(track: Track, why: string) {
  console.warn('playback failed', track.id, why)
  setState({ playing: false, buffering: false, error: `Couldn't play ${track.title}` })
}

/** load the current track. `play` starts it; `at` seeks first, in seconds. */
async function load(play: boolean, at = 0) {
  const track = currentTrack(getState())
  if (!audio || !track) return
  setState({ position: at, duration: (track.duration_ms ?? 0) / 1000, buffering: play, error: undefined })
  await attach(track)
  if (at) audio.currentTime = at
  mediaSession(track)
  if (play) await start()
  saveQueueSoon()
}

async function start() {
  if (!audio) return
  try {
    await audio.play()
  } catch (e) {
    // autoplay refused until the user interacts, or the load was replaced
    if ((e as Error).name !== 'AbortError') setState({ playing: false, buffering: false })
  }
}

// ---- actions

/** replace the queue and play from `index`. */
export function play(tracks: Track[], index = 0) {
  const playable = tracks.filter((t) => t.availability !== 'unavailable')
  const start = Math.max(0, playable.indexOf(tracks[index]))
  setState({ queue: playable, unshuffled: undefined, index: start, shuffle: false })
  void load(true)
}

/** shuffle a list and play it. */
export function shuffleAll(tracks: Track[]) {
  const playable = tracks.filter((t) => t.availability !== 'unavailable')
  setState({ queue: shuffled(playable), unshuffled: playable, index: 0, shuffle: true })
  void load(true)
}

export function toggle() {
  if (!audio) return
  const s = getState()
  if (!currentTrack(s)) return
  if (loadedId !== currentTrack(s)?.id) return void load(true, s.position)
  if (audio.paused) void start()
  else audio.pause()
}

export function next() {
  const s = getState()
  if (s.index + 1 < s.queue.length) {
    setState({ index: s.index + 1 })
    void load(true)
  } else if (s.repeat === 'all' && s.queue.length) {
    setState({ index: 0 })
    void load(true)
  } else {
    audio?.pause()
    seek(0)
  }
}

/** back to the start of the track, or the previous one in the first three seconds. */
export function previous() {
  const s = getState()
  if (s.position > 3 || s.index === 0) return seek(0)
  setState({ index: s.index - 1 })
  void load(true)
}

/** jump to a queue entry. */
export function playAt(index: number) {
  setState({ index })
  void load(true)
}

export function seek(seconds: number) {
  setState({ position: seconds })
  if (audio && loadedId === currentTrack(getState())?.id) audio.currentTime = seconds
}

export function setVolume(volume: number) {
  if (audio) audio.volume = volume
  localStorage.setItem('whio.volume', String(volume))
  setState({ volume })
}

export function setRepeat(repeat: Repeat) {
  setState({ repeat })
}

export function toggleShuffle() {
  const s = getState()
  const current = currentTrack(s)
  if (!current) return setState({ shuffle: !s.shuffle })
  if (s.shuffle) {
    const queue = s.unshuffled ?? s.queue
    setState({ shuffle: false, unshuffled: undefined, queue, index: Math.max(0, queue.indexOf(current)) })
  } else {
    const rest = s.queue.filter((_, i) => i !== s.index)
    setState({ shuffle: true, unshuffled: s.queue, queue: [current, ...shuffled(rest)], index: 0 })
  }
  saveQueueSoon()
}

/** after the current track. */
export function playNext(tracks: Track[]) {
  const s = getState()
  if (!s.queue.length) return play(tracks)
  const queue = [...s.queue]
  queue.splice(s.index + 1, 0, ...tracks)
  setState({ queue })
  saveQueueSoon()
}

export function addToQueue(tracks: Track[]) {
  const s = getState()
  if (!s.queue.length) return play(tracks)
  setState({ queue: [...s.queue, ...tracks] })
  saveQueueSoon()
}

/** move entries (by index) before or after another entry. */
export function moveInQueue(from: number[], to: number, position: 'before' | 'after') {
  const s = getState()
  const current = s.queue[s.index]
  const moving = from.map((i) => s.queue[i])
  const target = s.queue[to]
  const rest = s.queue.filter((_, i) => !from.includes(i))
  const at = rest.indexOf(target) + (position === 'after' ? 1 : 0)
  rest.splice(at, 0, ...moving)
  setState({ queue: rest, index: rest.indexOf(current) })
  saveQueueSoon()
}

export function removeFromQueue(indexes: number[]) {
  const s = getState()
  const current = s.queue[s.index]
  const queue = s.queue.filter((_, i) => !indexes.includes(i))
  if (!queue.includes(current)) {
    audio?.pause()
    setState({ queue, index: Math.min(s.index, Math.max(0, queue.length - 1)) })
    if (queue.length) void load(false)
  } else {
    setState({ queue, index: queue.indexOf(current) })
  }
  saveQueueSoon()
}

export function clearQueue() {
  audio?.pause()
  hls?.destroy()
  hls = undefined
  loadedId = undefined
  if (audio) audio.removeAttribute('src')
  setState({ queue: [], unshuffled: undefined, index: 0, position: 0, duration: 0, playing: false })
  void unwrap(api.DELETE('/api/v1/queue')).catch(() => undefined)
}

function shuffled<T>(list: T[]): T[] {
  const out = [...list]
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1))
    ;[out[i], out[j]] = [out[j], out[i]]
  }
  return out
}

// ---- reporting and the saved queue

function report(state: 'starting' | 'playing' | 'paused' | 'stopped') {
  const track = currentTrack(getState())
  if (!track || !audio) return
  lastReport = Date.now()
  void unwrap(api.POST('/api/v1/activity', {
    body: { client: CLIENT, track_id: track.id, state, position_ms: Math.round(audio.currentTime * 1000), at: new Date().toISOString() },
  })).catch(() => undefined)
}

let saveTimer: ReturnType<typeof setTimeout> | undefined
function saveQueueSoon() {
  clearTimeout(saveTimer)
  saveTimer = setTimeout(saveQueue, 2000)
}

function saveQueue() {
  const s = getState()
  if (!s.queue.length) return
  void unwrap(api.PUT('/api/v1/queue', {
    body: { entries: s.queue.slice(0, 1000).map((t) => t.id), current_index: s.index, position_ms: Math.round(s.position * 1000) },
  })).catch(() => undefined)
}

/** pick up the saved queue, paused where it was left. */
export async function restore() {
  if (getState().queue.length) return
  try {
    const saved = await unwrap(api.GET('/api/v1/queue', { params: { query: { limit: 500 } } }))
    if (getState().queue.length || !saved.items.length) return
    const queue = saved.items.map((i) => i.track)
    const index = Math.min(saved.current_index ?? 0, queue.length - 1)
    setState({ queue, index, position: saved.position_ms / 1000, duration: (queue[index].duration_ms ?? 0) / 1000 })
  } catch {
    // no saved queue
  }
}

function mediaSession(track: Track) {
  if (!('mediaSession' in navigator)) return
  navigator.mediaSession.metadata = new MediaMetadata({
    title: track.title,
    artist: artistLine(track),
    album: track.album?.title ?? '',
    artwork: [{ src: artworkUrl(track.id, 'track', 256), sizes: '512x512' }],
  })
}

if (audio) {
  audio.preload = 'auto'
  const rawVolume = getState().volume
  audio.volume = Number.isFinite(rawVolume) ? Math.min(1, Math.max(0, rawVolume)) : 1
  audio.addEventListener('playing', () => { setState({ playing: true, buffering: false }); report('playing') })
  audio.addEventListener('play', () => setState({ playing: true }))
  audio.addEventListener('pause', () => { setState({ playing: false }); report('paused'); saveQueue() })
  audio.addEventListener('waiting', () => setState({ buffering: true }))
  audio.addEventListener('loadedmetadata', () => { if (Number.isFinite(audio.duration)) setState({ duration: audio.duration }) })
  audio.addEventListener('timeupdate', () => {
    setState({ position: audio.currentTime })
    if (!audio.paused && Date.now() - lastReport > REPORT_EVERY_MS) { report('playing'); saveQueue() }
  })
  audio.addEventListener('ended', () => {
    report('stopped')
    if (getState().repeat === 'one') { seek(0); void start() } else next()
  })
  audio.addEventListener('error', () => {
    const track = currentTrack(getState())
    if (track && !hls) fail(track, audio.error?.message ?? 'media error')
  })
  if ('mediaSession' in navigator) {
    navigator.mediaSession.setActionHandler('play', toggle)
    navigator.mediaSession.setActionHandler('pause', toggle)
    navigator.mediaSession.setActionHandler('nexttrack', next)
    navigator.mediaSession.setActionHandler('previoustrack', previous)
    navigator.mediaSession.setActionHandler('seekto', (d) => d.seekTime != null && seek(d.seekTime))
  }
  window.addEventListener('pagehide', () => {
    const s = getState()
    if (!s.queue.length) return
    void fetch('/api/v1/queue', {
      method: 'PUT',
      credentials: 'same-origin',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        entries: s.queue.slice(0, 1000).map((t) => t.id),
        current_index: s.index,
        position_ms: Math.round(s.position * 1000),
      }),
      keepalive: true,
    }).catch(() => undefined)
  })
}
