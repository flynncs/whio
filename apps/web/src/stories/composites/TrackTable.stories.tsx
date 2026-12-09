import { useState } from 'react'
import type { Meta, StoryObj } from '@storybook/react-vite'
import type { Selection } from 'react-aria-components'
import { AlbumTheme, Pane, SelectionBar, TrackTable } from '@ui'
import { lateDrives, moss, mossbank } from '../../mocks/data'
import { BothDensities } from '../kit'

const meta = {
  title: 'Composites/TrackTable',
  component: TrackTable,
  tags: ['autodocs'],
  args: { tracks: mossbank, label: 'Mossbank', columns: ['plays', 'heart'], playingId: 't2' },
  parameters: {
    docs: {
      description: {
        component: `
every list of tracks. desktop: a table with keyboard nav, double-click or enter to play. touch: media rows, tap to play, long-press to select.

- \`columns\` pick from plays · album · heart · source. \`art\` shows covers (playlists, mixes; not albums).
- \`playingId\` marks the playing row in the album accent.
- \`selectionMode="multiple"\` adds checkboxes. pair with \`SelectionBar\` (desktop) or \`ActionBar\` (touch).
- \`onReorder\` adds drag handles (playlists only).
- unavailable tracks are dimmed and can't be played.`,
      },
    },
  },
} satisfies Meta<typeof TrackTable>
export default meta
type Story = StoryObj<typeof meta>

export const Album: Story = { render: (a) => <AlbumTheme theme={moss}><TrackTable {...a} /></AlbumTheme> }

export const Playlist: Story = {
  args: { tracks: lateDrives, label: 'Late drives', columns: ['album', 'plays', 'heart'], art: true, playingId: undefined },
}

export const SelectAndReorder: Story = {
  args: { tracks: lateDrives, label: 'Late drives', columns: ['album', 'heart'], art: true, playingId: undefined },
  render: function Render(a) {
    const [tracks, setTracks] = useState(a.tracks)
    const [sel, setSel] = useState<Selection>(new Set(['p2', 'p4']))
    const count = sel === 'all' ? tracks.length : sel.size
    return (
      <Pane label="late drives · editing" tone="accent">
        {count > 0 && <SelectionBar count={count} onClear={() => setSel(new Set())} hint="drag to reorder" actions={[
          { id: 'next', label: 'Play next', icon: 'queue' }, { id: 'add', label: 'Add to…', icon: 'plus' }, { id: 'rm', label: 'Remove', icon: 'trash', tone: 'danger' },
        ]} />}
        <TrackTable {...a} tracks={tracks} selectionMode="multiple" selectedKeys={sel} onSelectionChange={setSel}
          onReorder={(keys, target, pos) => setTracks((ts) => {
            const moving = ts.filter((t) => keys.has(t.id))
            const rest = ts.filter((t) => !keys.has(t.id))
            const i = rest.findIndex((t) => t.id === target) + (pos === 'after' ? 1 : 0)
            return [...rest.slice(0, i), ...moving, ...rest.slice(i)]
          })} />
      </Pane>
    )
  },
}

export const Touch: Story = { render: (a) => <BothDensities><AlbumTheme theme={moss}><TrackTable {...a} /></AlbumTheme></BothDensities> }
