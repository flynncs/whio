import type { Meta, StoryObj } from '@storybook/react-vite'
import { ChipGroup } from '@ui'
import { BothDensities, Spec } from '../kit'

const items = [
  { id: 'all', label: 'All' }, { id: 'albums', label: 'Albums', count: 412 }, { id: 'artists', label: 'Artists', count: 188 },
  { id: 'playlists', label: 'Playlists', count: 14 }, { id: 'loved', label: 'Loved', count: 903 },
]

const meta = {
  title: 'Primitives/ChipGroup',
  component: ChipGroup,
  tags: ['autodocs'],
  args: { 'aria-label': 'Library filter', items, defaultSelectedKeys: ['all'] },
  parameters: {
    docs: {
      description: {
        component: `
**use for** filters over a list: library scopes, log levels, download states. single or multiple selection.

26px tall (32 on touch). counts are mono. on touch, pass \`scroll\` to let the row scroll sideways instead of wrapping.

**don't** use chips as navigation (use \`Tabs\`) or as actions (use \`Button\`).`,
      },
    },
  },
} satisfies Meta<typeof ChipGroup>
export default meta
type Story = StoryObj<typeof meta>

export const Single: Story = {}
export const Multiple: Story = {
  args: {
    'aria-label': 'Log levels',
    selectionMode: 'multiple',
    items: [{ id: 'info', label: 'info' }, { id: 'ok', label: 'ok' }, { id: 'warn', label: 'warn', count: 2 }, { id: 'err', label: 'err', count: 1 }],
    defaultSelectedKeys: ['warn', 'err'],
  },
}
export const Touch: Story = {
  render: (a) => <BothDensities><Spec title="scrolls sideways on touch"><ChipGroup {...a} scroll /></Spec></BothDensities>,
}
