import type { Meta, StoryObj } from '@storybook/react-vite'
import { Heart, MonitorSpeaker, Pause, Play, Volume2 } from 'lucide-react'
import { Artwork } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Item, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { Link } from '@/components/ui/link'
import {
  AlbumTheme, MiniPlayer, MiniPlayerArtist, MiniPlayerOpen, MiniPlayerProgress, MiniPlayerText,
  MiniPlayerTitle, NowPlaying, NowPlayingArtist, NowPlayingHeader, NowPlayingTitle, NowPlayingVolume, UpNext, UpNextHeader, formatTime,
} from '@/components/ui/player'
import { Slider, SliderTrack } from '@/components/ui/slider'
import { moss, playing, upNext } from '../../mocks/data'
import { BothDensities, Spec } from '../kit'
import { Controls, LyricLines, Seek } from '../frame'

const meta = {
  title: 'Components/Player',
  component: NowPlaying,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
the player, as parts: \`NowPlaying\` for the right pane, \`MiniPlayer\` for the sidebar and the touch dock, \`Lyrics\` for the lyrics screen.
everything here takes the album accent from \`AlbumTheme\`, which is the only place colour comes from the music.`,
      },
    },
  },
} satisfies Meta<typeof NowPlaying>
export default meta
type Story = StoryObj<typeof meta>

const { track, state } = playing



export const Full: Story = {
  render: () => (
    <AlbumTheme accent={moss.accent} wash={moss.wash}>
      <NowPlaying className="w-80">
        <Artwork src={track.cover} size="fill" lift />
        <NowPlayingHeader>
          <NowPlayingTitle>{track.title}</NowPlayingTitle>
          <NowPlayingArtist>{track.artist} · {track.album}</NowPlayingArtist>
          <Button size="icon-sm" variant="ghost" aria-label="Loved" className="text-love"><Heart className="fill-current" /></Button>
        </NowPlayingHeader>
        <Seek />
        <Controls />
        <NowPlayingVolume>
          <Volume2 />
          <Slider aria-label="Volume" defaultValue={70} data-tone="neutral"><SliderTrack /></Slider>
          <Button size="sm" variant="ghost"><MonitorSpeaker />This device</Button>
        </NowPlayingVolume>
        <UpNext>
          <UpNextHeader><span>up next · from Mossbank</span><Link href="#">queue →</Link></UpNextHeader>
          {upNext.map((t) => (
            <Item key={t.id}>
              <Artwork src={t.cover} size={32} />
              <ItemContent><ItemTitle>{t.title}</ItemTitle><ItemDescription>{t.artist}</ItemDescription></ItemContent>
              <span className="font-mono text-num text-fg3">{t.duration}</span>
            </Item>
          ))}
        </UpNext>
      </NowPlaying>
    </AlbumTheme>
  ),
}

export const Mini: Story = {
  render: () => (
    <AlbumTheme accent={moss.accent} wash={moss.wash}>
      <BothDensities>
        <div className="flex flex-col gap-4 p-3">
          <MiniPlayer>
            <MiniPlayerOpen aria-label={`Open player: ${track.title}`}>
              <Artwork src={track.cover} size={44} />
              <MiniPlayerText><MiniPlayerTitle>{track.title}</MiniPlayerTitle><MiniPlayerArtist>{track.artist} · {formatTime(state.position)}</MiniPlayerArtist></MiniPlayerText>
            </MiniPlayerOpen>
            <Button size="icon" variant="ghost" aria-label="Play on…"><MonitorSpeaker /></Button>
            <Button size="icon" variant="ghost" aria-label="Pause" className="text-acc"><Pause className="fill-current" /></Button>
            <MiniPlayerProgress value={state.position / state.duration} />
          </MiniPlayer>
          <MiniPlayer variant="sidebar" className="w-58">
            <MiniPlayerOpen aria-label={`Open player: ${track.title}`}>
              <Artwork src={track.cover} size={40} />
              <MiniPlayerText><MiniPlayerTitle>{track.title}</MiniPlayerTitle><MiniPlayerArtist>{track.artist}</MiniPlayerArtist></MiniPlayerText>
            </MiniPlayerOpen>
            <Button size="icon-sm" aria-label="Play" className="border-acc text-acc"><Play className="fill-current" /></Button>
            <MiniPlayerProgress value={0.3} />
          </MiniPlayer>
        </div>
      </BothDensities>
    </AlbumTheme>
  ),
}


export const LyricsView: Story = {
  name: 'Lyrics',
  render: () => <AlbumTheme accent={moss.accent} wash={moss.wash}><Spec title="current line fills as it's sung"><div className="h-120 w-150"><LyricLines /></div></Spec></AlbumTheme>,
}
