import type { Meta, StoryObj } from '@storybook/react-vite'
import { Button } from '@/components/ui/button'
import { Dialog, DialogBody, DialogFooter, DialogHeader, DialogTitle, DialogTrigger, Modal } from '@/components/ui/dialog'
import { FieldDescription, Input, Label } from '@/components/ui/field'
import { TextField } from '@/components/ui/text-field'
import { DensityProvider } from '@/lib/density'

const meta = {
  title: 'Components/Dialog',
  component: Dialog,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
\`\`\`tsx
<DialogTrigger>
  <Button>Revoke…</Button>
  <Modal>
    <Dialog>
      <DialogHeader><DialogTitle>Revoke Old tablet?</DialogTitle></DialogHeader>
      <DialogBody>…</DialogBody>
      <DialogFooter>
        <Button variant="ghost" slot="close">Cancel</Button>
        <Button variant="danger">Revoke</Button>
      </DialogFooter>
    </Dialog>
  </Modal>
</DialogTrigger>
\`\`\`

**use for** confirms and short forms. centred on desktop, a bottom sheet on touch. esc, the scrim and × all close.
cancel first, the primary (or \`danger\`) last. say what will happen in the title, not "are you sure".`,
      },
    },
  },
} satisfies Meta<typeof Dialog>
export default meta
type Story = StoryObj<typeof meta>

const confirm = (
  <Dialog>
    <DialogHeader><DialogTitle>Revoke Old tablet?</DialogTitle></DialogHeader>
    <DialogBody><p>Apps signed in with this account stop working at once. This can't be undone.</p></DialogBody>
    <DialogFooter>
      <Button variant="ghost" slot="close">Cancel</Button>
      <Button variant="danger" slot="close">Revoke</Button>
    </DialogFooter>
  </Dialog>
)

export const Confirm: Story = {
  render: () => <DialogTrigger><Button>Revoke…</Button><Modal>{confirm}</Modal></DialogTrigger>,
}

export const Form: Story = {
  parameters: { docs: { story: { inline: false, height: '420px' } } },
  render: () => (
    <Modal defaultOpen>
      <Dialog>
        <DialogHeader><DialogTitle>New facade account</DialogTitle></DialogHeader>
        <DialogBody>
          <TextField defaultValue="Kitchen speaker" autoFocus>
            <Label>Name</Label>
            <Input />
            <FieldDescription>the app or device that will use it</FieldDescription>
          </TextField>
        </DialogBody>
        <DialogFooter>
          <Button variant="ghost" slot="close">Cancel</Button>
          <Button variant="primary">Create</Button>
        </DialogFooter>
      </Dialog>
    </Modal>
  ),
}

export const TouchSheet: Story = {
  parameters: { docs: { story: { inline: false, height: '420px' } } },
  globals: { viewport: { value: 'phone' } },
  render: () => <DensityProvider density="touch"><Modal defaultOpen>{confirm}</Modal></DensityProvider>,
}
