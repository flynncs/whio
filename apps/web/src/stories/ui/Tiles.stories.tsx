import type { Meta, StoryObj } from '@storybook/react-vite'
import { Rows, Tiles } from '@/components/tiles'
import { albumTiles, artistTiles, historyDays } from '../../mocks/data'
import { BothDensities } from '../kit'

const meta = {
  title: 'Blocks/Tiles',
  component: Tiles,
  parameters: {
    docs: {
      description: {
        component: `tiles and short lists from view models (\`TileView\`, \`RowView\` in \`@/lib/types\`). \`Tiles\` composes Card the same way everywhere: art links to the thing, the play button shows on hover. \`layout="wrap"\` for a whole library, the default row for shelves. \`Rows\` composes Item with a right-aligned mono meta and an optional play button.`,
      },
    },
  },
  args: { items: albumTiles.slice(0, 5) },
} satisfies Meta<typeof Tiles>
export default meta
type Story = StoryObj<typeof meta>

export const Shelf: Story = { render: (args) => <BothDensities><Tiles {...args} onPlay={() => {}} /></BothDensities> }
export const Wrap: Story = { render: () => <BothDensities><Tiles items={albumTiles} layout="wrap" onPlay={() => {}} /></BothDensities> }
export const Artists: Story = { render: () => <BothDensities><Tiles items={artistTiles} layout="wrap" /></BothDensities> }
export const ShortList: Story = { render: () => <BothDensities><Rows items={historyDays[0].rows} onPlay={() => {}} /></BothDensities> }
