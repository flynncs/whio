import type { Meta, StoryObj } from '@storybook/react-vite'
import { Badge, Status, StatusDot } from '@/components/ui/badge'
import { Kbd } from '@/components/ui/kbd'
import { Spec, Stack } from '../kit'

const meta = {
  title: 'Components/Badge',
  component: Badge,
  tags: ['autodocs'],
  args: { children: 'ready', tone: 'ok' },
  parameters: {
    docs: {
      description: {
        component: `
**use for** short inline status next to text: counts, states, tags. 18px tall, mono, lowercase.

- \`Status\` is a dot plus a word, for table cells and rows.
- \`StatusDot\` alone is for dense lists where the row already says what it is.
- \`Kbd\` shows a key.

**don't** put a Badge in a row of buttons, or use colour without a word.`,
      },
    },
  },
} satisfies Meta<typeof Badge>
export default meta
type Story = StoryObj<typeof meta>

export const Playground: Story = {}

export const Tones: Story = {
  render: () => (
    <Stack>
      <Spec title="badge">
        <Badge>neutral</Badge><Badge tone="accent">new</Badge><Badge tone="ok">ready</Badge>
        <Badge tone="warn">stale</Badge><Badge tone="bad">failed</Badge><Badge tone="ok"><StatusDot tone="ok" />online</Badge>
      </Spec>
      <Spec title="status · status dot">
        <Status tone="ok">connected</Status><Status tone="warn">token expires in 2d</Status><Status tone="bad">401</Status>
        <StatusDot tone="accent" />
      </Spec>
      <Spec title="kbd"><Kbd>/</Kbd><Kbd>⌘K</Kbd><Kbd>space</Kbd></Spec>
    </Stack>
  ),
}
