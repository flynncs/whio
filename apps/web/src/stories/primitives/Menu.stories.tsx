import type { Meta, StoryObj } from '@storybook/react-vite'
import { IconButton, Menu, MenuItem, MenuSeparator, Select } from '@ui'
import { Spec, Stack } from '../kit'

const meta = {
  title: 'Primitives/Menu',
  component: Menu,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
**use for** secondary actions on a thing (row "more", pane overflow). items can carry an icon and a shortcut. destructive items go last, after a separator, with \`tone="danger"\`.

\`Select\` picks one value from a list in a form.

on touch both open as action sheets, from the same component.`,
      },
    },
  },
} satisfies Meta<typeof Menu>
export default meta
type Story = StoryObj<typeof meta>

export const RowMenu: Story = {
  args: { label: 'Track actions', trigger: <IconButton icon="more" label="More" />, children: null },
  render: (a) => (
    <Menu {...a}>
      <MenuItem id="next" icon="queue" shortcut="⇧N">Play next</MenuItem>
      <MenuItem id="add" icon="plus">Add to playlist…</MenuItem>
      <MenuItem id="album" icon="disc">Go to album</MenuItem>
      <MenuSeparator />
      <MenuItem id="remove" icon="trash" tone="danger">Remove from playlist</MenuItem>
    </Menu>
  ),
}

export const SelectField: Story = {
  name: 'Select',
  args: RowMenu.args,
  render: () => (
    <Stack>
      <Spec title="select">
        <div style={{ width: 280 }}>
          <Select label="Transcode" defaultSelectedKey="opus160" options={[
            { id: 'orig', label: 'Original', hint: 'flac' }, { id: 'opus160', label: 'Opus 160k' }, { id: 'opus96', label: 'Opus 96k' }, { id: 'mp3', label: 'MP3 320k', disabled: true },
          ]} />
        </div>
      </Spec>
    </Stack>
  ),
}
