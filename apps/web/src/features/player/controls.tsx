// the player's controls, wired to the engine. shared by the side pane, the touch screen and the mini players.
import { useState } from 'react'
import { LoaderCircle, Pause, Play, Repeat, Repeat1, Shuffle, SkipBack, SkipForward, Volume1, Volume2, VolumeX } from 'lucide-react'
import { artistLine, artworkUrl } from '@api/media'
import { Artwork } from '@/components/ui/artwork'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { MiniPlayer, MiniPlayerArtist, MiniPlayerOpen, MiniPlayerProgress, MiniPlayerText, MiniPlayerTitle, NowPlayingVolume, Transport, TransportButton, TransportPlay, formatTime } from '@/components/ui/player'
import { Slider, SliderTrack } from '@/components/ui/slider'
import { currentTrack, player, usePlayer } from '@/player'

export function PlayIcon() {
  const playing = usePlayer((s) => s.playing)
  const buffering = usePlayer((s) => s.buffering)
  if (buffering) return <LoaderCircle className="animate-spin fill-none!" />
  return playing ? <Pause /> : <Play />
}

const usePlayLabel = () => (usePlayer((s) => s.playing) ? 'Pause' : 'Play')

/** seek bar with elapsed and remaining time. drags locally, seeks on release. */
export function Seek() {
  const position = usePlayer((s) => s.position)
  const duration = usePlayer((s) => s.duration)
  const [dragging, setDragging] = useState<number>()
  const at = dragging ?? position
  return (
    <Slider
      aria-label="Seek"
      value={at}
      minValue={0}
      maxValue={Math.max(duration, 1)}
      step={1}
      onChange={(v) => setDragging(v as number)}
      onChangeEnd={(v) => { setDragging(undefined); player.seek(v as number) }}
    >
      <SliderTrack />
      <div className="flex items-center justify-between font-mono text-num text-fg3">
        <span>{formatTime(at)}</span><Badge>hls · aac</Badge><span>−{formatTime(Math.max(0, duration - at))}</span>
      </div>
    </Slider>
  )
}

export function Controls() {
  const shuffle = usePlayer((s) => s.shuffle)
  const repeat = usePlayer((s) => s.repeat)
  const label = usePlayLabel()
  return (
    <Transport>
      <TransportButton aria-label="Shuffle" aria-pressed={shuffle} data-on={shuffle || undefined} onPress={player.toggleShuffle}><Shuffle /></TransportButton>
      <TransportButton aria-label="Previous" onPress={player.previous}><SkipBack /></TransportButton>
      <TransportPlay aria-label={label} onPress={player.toggle}><PlayIcon /></TransportPlay>
      <TransportButton aria-label="Next" onPress={player.next}><SkipForward /></TransportButton>
      <TransportButton
        aria-label={repeat === 'one' ? 'Repeat one' : repeat === 'all' ? 'Repeat all' : 'Repeat off'}
        data-on={repeat !== 'off' || undefined}
        onPress={() => player.setRepeat(repeat === 'off' ? 'all' : repeat === 'all' ? 'one' : 'off')}
      >
        {repeat === 'one' ? <Repeat1 /> : <Repeat />}
      </TransportButton>
    </Transport>
  )
}

export function Volume() {
  const volume = usePlayer((s) => s.volume)
  const Icon = volume === 0 ? VolumeX : volume < 0.5 ? Volume1 : Volume2
  return (
    <NowPlayingVolume>
      <Icon />
      <Slider aria-label="Volume" value={Math.round(volume * 100)} onChange={(v) => player.setVolume((v as number) / 100)} data-tone="neutral"><SliderTrack /></Slider>
    </NowPlayingVolume>
  )
}

/** the compact player. `variant="sidebar"` on desktop, the dock above the tabs on touch. */
export function Mini({ variant, onOpen }: { variant: 'sidebar' | 'dock'; onOpen: () => void }) {
  const track = usePlayer(currentTrack)
  const position = usePlayer((s) => s.position)
  const duration = usePlayer((s) => s.duration)
  const label = usePlayLabel()
  if (!track) return null
  return (
    <MiniPlayer variant={variant}>
      <MiniPlayerOpen aria-label={`Open player: ${track.title}`} onPress={onOpen}>
        <Artwork src={artworkUrl(track.id, 'track', 44)} size={variant === 'dock' ? 44 : 40} />
        <MiniPlayerText>
          <MiniPlayerTitle>{track.title}</MiniPlayerTitle>
          <MiniPlayerArtist>{artistLine(track)}{variant === 'dock' && ` · ${formatTime(position)}`}</MiniPlayerArtist>
        </MiniPlayerText>
      </MiniPlayerOpen>
      <Button size={variant === 'dock' ? 'icon' : 'icon-sm'} variant="ghost" aria-label={label} className="text-acc [&_svg]:fill-current" onPress={player.toggle}><PlayIcon /></Button>
      <MiniPlayerProgress value={duration ? position / duration : 0} />
    </MiniPlayer>
  )
}
