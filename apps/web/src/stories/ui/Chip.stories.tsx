import type { Meta, StoryObj } from '@storybook/react-vite'
import { Chip, ChipCount, ChipGroup } from '@/components/ui/chip'
import { BothDensities } from '../kit'

const meta = {
  title: 'Components/Chip',
  component: ChipGroup,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
\`\`\`tsx
<ChipGroup aria-label="Library" defaultSelectedKeys={['all']}>
  <Chip id="all">All</Chip>
  <Chip id="albums">Albums <ChipCount>412</ChipCount></Chip>
</ChipGroup>
\`\`\`

**use for** filters over a list: library scopes, log levels, download states. single or multiple selection.
26px tall (32 on touch). on phones add \`data-scroll\` so the row scrolls sideways instead of wrapping.

**don't** use chips as navigation (use Tabs) or as actions (use Button).`,
      },
    },
  },
} satisfies Meta<typeof ChipGroup>
export default meta
type Story = StoryObj<typeof meta>

const library = (
  <>
    <Chip id="all">All</Chip>
    <Chip id="albums">Albums <ChipCount>412</ChipCount></Chip>
    <Chip id="artists">Artists <ChipCount>188</ChipCount></Chip>
    <Chip id="playlists">Playlists <ChipCount>14</ChipCount></Chip>
    <Chip id="loved">Loved <ChipCount>903</ChipCount></Chip>
  </>
)

export const Single: Story = {
  render: () => <ChipGroup aria-label="Library" defaultSelectedKeys={['all']}>{library}</ChipGroup>,
}

export const Multiple: Story = {
  render: () => (
    <ChipGroup aria-label="Log levels" selectionMode="multiple" defaultSelectedKeys={['warn', 'err']}>
      <Chip id="info">info</Chip><Chip id="ok">ok</Chip>
      <Chip id="warn">warn <ChipCount>2</ChipCount></Chip><Chip id="err">err <ChipCount>1</ChipCount></Chip>
    </ChipGroup>
  ),
}

export const Touch: Story = {
  render: () => <BothDensities><div className="p-3"><ChipGroup aria-label="Library" defaultSelectedKeys={['all']} data-scroll>{library}</ChipGroup></div></BothDensities>,
}
