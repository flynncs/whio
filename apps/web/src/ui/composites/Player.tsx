import type { CSSProperties, ReactNode } from 'react'
import { Button as AriaButton } from 'react-aria-components'
import { Icon } from '../icon'
import { Artwork } from '../primitives/Artwork'
import { Button, IconButton } from '../primitives/Button'
import { Slider } from '../primitives/Progress'
import { Badge } from '../primitives/Badge'
import { MediaRow } from './Rows'
import type { AlbumTheme as Theme, LyricLine, TrackView } from '../types'
import './player.css'
import '../primitives/button.css'
import { UiLink } from '../link'

/** sets --acc and --wash from the album (stored on the album row, never computed client side). */
export function AlbumTheme({ theme, children }: { theme?: Theme; children: ReactNode }) {
  if (!theme) return <>{children}</>
  return <div className="w-theme" style={{ '--acc': theme.accent, '--wash': theme.wash } as CSSProperties}>{children}</div>
}

export interface PlayerState { playing: boolean; shuffle?: boolean; repeat?: 'off' | 'all' | 'one'; position: number; duration: number }
export interface PlayerHandlers { onToggle?: () => void; onPrev?: () => void; onNext?: () => void; onShuffle?: () => void; onRepeat?: () => void; onSeek?: (s: number) => void }

const fmt = (s: number) => `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(Math.floor(s % 60)).padStart(2, '0')}`

export function Seek({ state, format, onSeek }: { state: PlayerState; format?: string; onSeek?: (s: number) => void }) {
  return (
    <Slider label="Seek" value={state.position} maxValue={state.duration} onChange={onSeek}
      start={fmt(state.position)} middle={format && <Badge>{format}</Badge>} end={`−${fmt(state.duration - state.position)}`} />
  )
}

export function Transport({ state, ...h }: { state: PlayerState } & PlayerHandlers) {
  return (
    <div className="w-transport">
      <IconButton icon="shuffle" label="Shuffle" shortcut="s" onPress={h.onShuffle} data-on={state.shuffle || undefined} />
      <IconButton icon="prev" label="Previous" shortcut="p" onPress={h.onPrev} style={{ color: 'var(--fg)' }} />
      <AriaButton className="w-btn main" data-variant="primary" data-icon-only aria-label={state.playing ? 'Pause' : 'Play'} onPress={h.onToggle}>
        <Icon name={state.playing ? 'pause' : 'play'} size={20} />
      </AriaButton>
      <IconButton icon="next" label="Next" shortcut="n" onPress={h.onNext} style={{ color: 'var(--fg)' }} />
      <IconButton icon="repeat" label="Repeat" shortcut="r" onPress={h.onRepeat} data-on={state.repeat !== 'off' && state.repeat ? true : undefined} />
    </div>
  )
}

export interface NowPlayingProps extends PlayerHandlers {
  track: TrackView
  state: PlayerState
  format?: string
  device?: string
  upNext?: TrackView[]
  upNextFrom?: string
  volume?: number
}

/** the right pane's player: cover, title, seek, transport, volume and device, up next with art. */
export function NowPlaying({ track, state, format, device = 'This device', upNext = [], upNextFrom, volume = 70, ...h }: NowPlayingProps) {
  return (
    <div className="w-np">
      <Artwork src={track.cover} size="fill" lift alt="" />
      <div className="title">
        <div>
          <div className="name w-ell">{track.title}</div>
          <div className="by w-ell">{track.artist}{track.album && ` · ${track.album}`}</div>
        </div>
        <IconButton icon={track.loved ? 'heart' : 'heartOutline'} label={track.loved ? 'Loved' : 'Love'} shortcut="l" size="sm" style={{ color: 'var(--love)' }} />
      </div>
      <Seek state={state} format={format} onSeek={h.onSeek} />
      <Transport state={state} {...h} />
      <div className="vol">
        <Icon name="volume" />
        <Slider label="Volume" defaultValue={volume} tone="neutral" />
        <Button size="sm" variant="ghost" icon="speaker">{device}</Button>
      </div>
      {upNext.length > 0 && (
        <div className="next">
          <div className="head"><span className="w-cap">up next{upNextFrom && ` · from ${upNextFrom}`}</span><UiLink className="w-cap" href="/queue">queue →</UiLink></div>
          {upNext.map((t) => <MediaRow key={t.id} cover={t.cover} artSize={32} title={t.title} subtitle={t.artist} trailing={<span className="w-num">{t.duration}</span>} />)}
        </div>
      )}
    </div>
  )
}

/** compact player: in the sidebar on desktop screens without the right pane, above the tabs on touch. */
export function MiniPlayer({ track, state, place = 'dock', onToggle, onOpen }: { track: TrackView; state: PlayerState; place?: 'sidebar' | 'dock'; onToggle?: () => void; onOpen?: () => void }) {
  return (
    <div className="w-mini" data-place={place}>
      <AriaButton onPress={onOpen} aria-label={`Open player: ${track.title}`} style={{ all: 'unset', display: 'flex', alignItems: 'center', gap: 10, flex: 1, minWidth: 0 }}>
        <Artwork src={track.cover} size={place === 'sidebar' ? 40 : 44} />
        <span className="txt"><span className="t w-ell">{track.title}</span><span className="w-cap w-ell">{track.artist} · {fmt(state.position)}</span></span>
      </AriaButton>
      {place === 'dock' && <IconButton icon="speaker" label="Play on…" />}
      <IconButton icon={state.playing ? 'pause' : 'play'} label={state.playing ? 'Pause' : 'Play'} shortcut="space" onPress={onToggle} variant={place === 'sidebar' ? 'default' : 'ghost'} size={place === 'sidebar' ? 'sm' : 'md'} style={{ color: 'var(--acc)', borderColor: 'var(--acc)' }} />
      <span className="pos" aria-hidden="true"><i style={{ width: `${(state.position / state.duration) * 100}%` }} /></span>
    </div>
  )
}

/** synced lines. the current line is larger and fills with the album accent as it's sung. click a line to seek. */
export function Lyrics({ lines, current, progress = 0.4, onSeekLine }: { lines: LyricLine[]; current: number; progress?: number; onSeekLine?: (i: number) => void }) {
  return (
    <div className="w-lyrics" aria-live="off">
      {lines.map((l, i) => {
        if (!l.text) return <div className="gap" key={i} aria-hidden="true"><i /><i /><i /></div>
        if (i !== current) {
          return (
            <button key={i} className="ln" data-past={i < current || undefined} onClick={() => onSeekLine?.(i)} style={{ opacity: i < current ? Math.max(0.35, 1 - (current - i) * 0.15) : Math.max(0.4, 1 - (i - current - 1) * 0.15) }}>
              {l.text}
            </button>
          )
        }
        const cut = Math.round(l.text.length * progress)
        const at = l.text.lastIndexOf(' ', cut) > 0 ? l.text.lastIndexOf(' ', cut) : cut
        return (
          <button key={i} className="ln" data-current aria-current="true" onClick={() => onSeekLine?.(i)}>
            <span className="sung">{l.text.slice(0, at)}</span>{l.text.slice(at)}
          </button>
        )
      })}
    </div>
  )
}
