import type { Meta, StoryObj } from '@storybook/react-vite'
import { Button, ToastView, Toasts, toast } from '@ui'
import { Spec, Stack } from '../kit'

const meta = {
  title: 'Primitives/Toast',
  component: ToastView,
  tags: ['autodocs'],
  args: { message: 'Added 3 tracks to Late drives', tone: 'ok' },
  parameters: {
    docs: {
      description: {
        component: `
confirms something that happened, bottom right (bottom, above the tab bar, on touch). one line. offer \`undo\` when the action can be undone.

call \`toast({ message, tone, action })\` from anywhere. \`<Toasts />\` is mounted once by the app.`,
      },
    },
  },
} satisfies Meta<typeof ToastView>
export default meta
type Story = StoryObj<typeof meta>

export const Playground: Story = {}
export const All: Story = {
  render: () => (
    <Stack>
      <Spec title="tones">
        <ToastView message="Added 3 tracks to Late drives" action={{ label: 'Undo', onAction: () => {} }} />
        <ToastView message="Download failed · 403 from source" tone="bad" action={{ label: 'Retry', onAction: () => {} }} />
      </Spec>
      <Spec title="live">
        <Button onPress={() => toast({ message: 'Copied to clipboard' })}>Show a toast</Button>
        <Toasts />
      </Spec>
    </Stack>
  ),
}
