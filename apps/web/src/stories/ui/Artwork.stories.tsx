import type { Meta, StoryObj } from '@storybook/react-vite'
import { Artwork, Mosaic } from '@/components/ui/artwork'
import { cover } from '../../mocks/data'
import { Spec, Stack } from '../kit'

const meta = {
  title: 'Components/Artwork',
  component: Artwork,
  tags: ['autodocs'],
  args: { src: cover(1), size: 120 },
  parameters: {
    docs: {
      description: {
        component: `
cover art at a fixed set of sizes: 24 32 40 44 48 56 64 120 200, or \`fill\`. \`shape="round"\` for artists and people. \`lift\` adds the shadow used on the hero and player.

with no \`src\` it shows a quiet placeholder. \`Mosaic\` is four covers for a playlist without its own art; size it with a class.`,
      },
    },
  },
} satisfies Meta<typeof Artwork>
export default meta
type Story = StoryObj<typeof meta>

export const Playground: Story = {}
export const Sizes: Story = {
  render: () => (
    <Stack>
      <Spec title="sizes">{([24, 32, 40, 48, 64, 120] as const).map((s) => <Artwork key={s} src={cover(3)} size={s} />)}</Spec>
      <Spec title="round · lift · empty · mosaic">
        <Artwork src={cover(5)} size={64} shape="round" /><Artwork src={cover(2)} size={120} lift /><Artwork size={64} />
        <Mosaic srcs={[cover(1), cover(2), cover(3), cover(4)]} className="size-30" />
      </Spec>
    </Stack>
  ),
}
