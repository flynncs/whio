import type { Meta, StoryObj } from '@storybook/react-vite'
import { Shuffle } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Kbd } from '@/components/ui/kbd'
import { Tooltip, TooltipTrigger } from '@/components/ui/tooltip'

const meta = {
  title: 'Components/Tooltip',
  component: Tooltip,
  tags: ['autodocs'],
  parameters: { docs: { description: { component: 'names an icon-only control and shows its shortcut. never the only place information lives.' } } },
} satisfies Meta<typeof Tooltip>
export default meta
type Story = StoryObj<typeof meta>

export const Open: Story = {
  render: () => (
    <div className="p-10">
      <TooltipTrigger defaultOpen>
        <Button size="icon" variant="ghost" aria-label="Shuffle"><Shuffle /></Button>
        <Tooltip>Shuffle <Kbd>s</Kbd></Tooltip>
      </TooltipTrigger>
    </div>
  ),
}
