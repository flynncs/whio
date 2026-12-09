import { useState } from 'react'
import type { Meta, StoryObj } from '@storybook/react-vite'
import { AlbumTheme, Lyrics, MiniPlayer, NowPlaying, Pane } from '@ui'
import { blue, lyrics, moss, playing, rose, upNext } from '../../mocks/data'
import { Spec } from '../kit'

const meta = {
  title: 'Composites/Player',
  component: NowPlaying,
  tags: ['autodocs'],
  args: { ...playing, format: 'flac 24/48', device: 'This device', upNext, upNextFrom: 'Mossbank' },
  decorators: [(S) => <AlbumTheme theme={moss}><S /></AlbumTheme>],
  parameters: {
    docs: {
      description: {
        component: `
everything that plays. wrap in \`AlbumTheme\` with the playing album's colours: it sets \`--acc\` and \`--wash\` for the header, player and playing row only. nothing else takes album colour.

- \`NowPlaying\` the right pane: cover, title, seek, transport, volume, device, up next with art.
- \`MiniPlayer\` \`place="sidebar"\` on desktop screens without the right pane; \`place="dock"\` above the tab bar on touch.
- \`Lyrics\` synced lines. current line larger, sung words in the accent, click a line to seek.`,
      },
    },
  },
} satisfies Meta<typeof NowPlaying>
export default meta
type Story = StoryObj<typeof meta>

export const RightPane: Story = { render: (a) => <div style={{ width: 340 }}><Pane label="now playing" wash><NowPlaying {...a} /></Pane></div> }

export const Themes: Story = {
  parameters: { docs: { description: { story: 'the same player under three covers. accent is OKLCH L .80 C .08, wash L .20 C .025, hue from the cover.' } } },
  render: (a) => (
    <div style={{ display: 'flex', gap: 24 }}>
      {[moss, blue, rose].map((t, i) => (
        <AlbumTheme key={i} theme={t}><div style={{ width: 300 }}><Pane label="now playing" wash><NowPlaying {...a} upNext={[]} /></Pane></div></AlbumTheme>
      ))}
    </div>
  ),
}

export const Mini: Story = {
  render: (a) => (
    <div style={{ display: 'flex', gap: 32, alignItems: 'flex-start' }}>
      <Spec title="sidebar"><div style={{ width: 232 }}><MiniPlayer track={a.track} state={a.state} place="sidebar" /></div></Spec>
      <Spec title="dock · touch"><div style={{ width: 390 }}><MiniPlayer track={a.track} state={a.state} /></div></Spec>
    </div>
  ),
}

export const LiveLyrics: Story = {
  render: function Render() {
    const [cur, setCur] = useState(4)
    return <div style={{ maxWidth: 560 }}><Lyrics lines={lyrics} current={cur} progress={0.55} onSeekLine={setCur} /></div>
  },
}
