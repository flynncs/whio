import type { Meta, StoryObj } from '@storybook/react-vite'
import { AlbumCard, CardRow } from '@ui'
import { cover } from '../../mocks/data'
import { BothDensities } from '../kit'

const meta = {
  title: 'Composites/Cards',
  component: CardRow,
  tags: ['autodocs'],
  args: { cols: 5, children: null },
  parameters: { docs: { description: { component: 'album and mix grids on home and library. `CardRow` is a grid on desktop and a sideways scrolling row on touch. `AlbumCard` shows a play button on hover when `onPlay` is given.' } } },
} satisfies Meta<typeof CardRow>
export default meta
type Story = StoryObj<typeof meta>

const names = ['Mossbank', 'Tidewater', 'Hut', 'Night rivers', 'Ridge', 'Kōwhai', 'Braided', 'Late drives']
export const Row: Story = {
  render: (a) => (
    <BothDensities>
      <CardRow {...a}>{names.slice(0, 5).map((n, i) => <AlbumCard key={n} cover={cover(i + 1)} title={n} subtitle={`${2019 + i} · album`} onPlay={() => {}} />)}</CardRow>
    </BothDensities>
  ),
}
