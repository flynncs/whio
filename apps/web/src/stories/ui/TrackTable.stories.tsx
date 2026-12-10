import type { Meta, StoryObj } from '@storybook/react-vite'
import { useState } from 'react'
import type { Selection } from 'react-aria-components'
import { TrackTable } from '@/components/track-table'
import { AlbumTheme } from '@/components/ui/player'
import { lateDrives, moss, mossbank } from '../../mocks/data'
import { BothDensities } from '../kit'

const meta = {
  title: 'Blocks/TrackTable',
  component: TrackTable,
  tags: ['autodocs'],
  args: { tracks: mossbank, 'aria-label': 'Mossbank', playingId: 't2', onMore: () => {} },
  parameters: {
    docs: {
      description: {
        component: `
every track list in the app: a \`Table\` on desktop, a \`List\` on touch. it's a block, built from those parts, because every
track list has the same shape. if a screen needs something else, compose \`Table\` / \`Row\` / \`Cell\` directly.

double click or enter plays. \`selectionMode="multiple"\` adds checkboxes (pair it with a SelectionBar). \`onReorder\` adds drag handles.
the playing row takes the album accent, so wrap it in \`AlbumTheme\`.`,
      },
    },
  },
  render: (a) => <AlbumTheme accent={moss.accent} wash={moss.wash}><BothDensities><TrackTable {...a} /></BothDensities></AlbumTheme>,
} satisfies Meta<typeof TrackTable>
export default meta
type Story = StoryObj<typeof meta>

export const Album: Story = {}
export const Playlist: Story = { args: { tracks: lateDrives, 'aria-label': 'Late drives', art: true, columns: ['album', 'heart'], playingId: 'p1' } }

type Args = Parameters<typeof TrackTable>[0]

function SelectingDemo(a: Args) {
  const [sel, setSel] = useState<Selection>(new Set(['t2', 't4']))
  return <BothDensities><TrackTable {...a} selectionMode="multiple" selectedKeys={sel} onSelectionChange={setSel} /></BothDensities>
}

function ReorderDemo(a: Args) {
  const [tracks, setTracks] = useState(lateDrives)
  return (
    <BothDensities>
      <TrackTable {...a} tracks={tracks} art columns={[]} onMore={undefined} onReorder={(keys, target, pos) => {
        const moving = tracks.filter((t) => keys.has(t.id))
        const rest = tracks.filter((t) => !keys.has(t.id))
        const at = rest.findIndex((t) => t.id === target) + (pos === 'after' ? 1 : 0)
        setTracks([...rest.slice(0, at), ...moving, ...rest.slice(at)])
      }} />
    </BothDensities>
  )
}

export const Selecting: Story = { render: (a) => <SelectingDemo {...a} /> }
export const Reorder: Story = { render: (a) => <ReorderDemo {...a} /> }
