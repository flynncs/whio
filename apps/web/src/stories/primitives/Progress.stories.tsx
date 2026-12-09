import type { Meta, StoryObj } from '@storybook/react-vite'
import { Progress, Slider } from '@ui'
import { Stack } from '../kit'

const meta = {
  title: 'Primitives/Progress',
  component: Progress,
  tags: ['autodocs'],
  args: { label: 'night rivers', value: 62, showValue: true },
  parameters: {
    docs: {
      description: {
        component: `
\`Progress\` shows work: downloads, scans, disk use. \`tone\` ok when done, bad when failed or over a limit.

\`Slider\` sets a value: volume, crossfade. \`start\`, \`middle\`, \`end\` are optional labels under the track.`,
      },
    },
  },
} satisfies Meta<typeof Progress>
export default meta
type Story = StoryObj<typeof meta>

export const Playground: Story = {}
export const All: Story = {
  render: () => (
    <div style={{ width: 360 }}>
      <Stack gap={20}>
        <Progress label="night rivers" value={62} showValue />
        <Progress label="ridge" value={100} tone="ok" showValue valueLabel="done" />
        <Progress label="/music" value={91} tone="bad" showValue />
        <Progress label="scan" value={30} tone="neutral" />
        <Slider label="Crossfade" defaultValue={4} maxValue={12} start="off" end="12s" />
        <Slider label="Volume" defaultValue={70} tone="neutral" />
      </Stack>
    </div>
  ),
}
