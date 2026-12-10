import type { Meta, StoryObj } from '@storybook/react-vite'
import { Button } from '@/components/ui/button'
import { Toaster, toast } from '@/components/ui/toast'
import { Spec } from '../kit'

const meta = {
  title: 'Components/Toast',
  component: Toaster,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
put one \`<Toaster />\` at the app root, then call \`toast({ message, tone, action })\` from anywhere.
for results of something the user did: saved, copied, failed. one line, lowercase, no full stop. an action only when it undoes or retries.`,
      },
    },
  },
} satisfies Meta<typeof Toaster>
export default meta
type Story = StoryObj<typeof meta>

export const Examples: Story = {
  render: () => (
    <>
      <Spec title="press to show">
        <Button onPress={() => toast({ message: 'copied password' })}>Neutral</Button>
        <Button onPress={() => toast({ message: 'saved settings', tone: 'ok' })}>Ok</Button>
        <Button onPress={() => toast({ message: 'last.fm rejected the key', tone: 'bad', action: { label: 'retry', onAction: () => {} } })}>Bad with action</Button>
      </Spec>
      <Toaster />
    </>
  ),
}
