import type { Meta, StoryObj } from '@storybook/react-vite'
import { Button, DensityProvider, Dialog, TextField } from '@ui'

const meta = {
  title: 'Primitives/Dialog',
  component: Dialog,
  tags: ['autodocs'],
  args: { title: 'Revoke Old tablet?', children: null },
  parameters: {
    docs: {
      description: {
        component: `
**use for** confirms and short forms. centred on desktop, a bottom sheet on touch. esc, the scrim and × all close.

footer actions: cancel first, primary (or \`danger\` for destructive confirms) last. say what will happen in the title, not "are you sure".`,
      },
    },
  },
} satisfies Meta<typeof Dialog>
export default meta
type Story = StoryObj<typeof meta>

const body = <p className="w-small" style={{ margin: 0 }}>Apps signed in with this account stop working at once. This can't be undone.</p>

export const Confirm: Story = {
  render: (a) => (
    <Dialog {...a} trigger={<Button>Revoke…</Button>} actions={(close) => (<><Button variant="ghost" onPress={close}>Cancel</Button><Button variant="danger" onPress={close}>Revoke</Button></>)}>
      {body}
    </Dialog>
  ),
}

export const Open: Story = {
  parameters: { docs: { story: { inline: false, height: '420px' } } },
  render: () => (
    <Dialog title="New facade account" defaultOpen actions={<><Button variant="ghost">Cancel</Button><Button variant="primary">Create</Button></>}>
      <TextField label="Name" hint="the app or device that will use it" defaultValue="Kitchen speaker" />
    </Dialog>
  ),
}

export const TouchSheet: Story = {
  parameters: { docs: { story: { inline: false, height: '420px' } }, viewport: { defaultViewport: 'phone' } },
  globals: { viewport: { value: 'phone' } },
  render: () => (
    <DensityProvider density="touch">
      <Dialog title="Revoke Old tablet?" defaultOpen actions={<><Button variant="ghost" full>Cancel</Button><Button variant="danger" full>Revoke</Button></>}>{body}</Dialog>
    </DensityProvider>
  ),
}
