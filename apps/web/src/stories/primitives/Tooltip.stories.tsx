import type { Meta, StoryObj } from '@storybook/react-vite'
import { Button, Tooltip } from '@ui'

const meta = {
  title: 'Primitives/Tooltip',
  component: Tooltip,
  tags: ['autodocs'],
  args: { label: 'Shuffle', shortcut: 's', children: <Button>hover me</Button> },
  parameters: {
    docs: { description: { component: 'names an icon-only control and shows its shortcut. `IconButton` adds one for you, so you rarely use this directly. never put sentences or anything interactive in a tooltip.' } },
  },
} satisfies Meta<typeof Tooltip>
export default meta
export const Playground: StoryObj<typeof meta> = {}
