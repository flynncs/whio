import type { Meta, StoryObj } from '@storybook/react-vite'
import { Disc3, Ellipsis, ListPlus, Plus, Trash2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/field'
import { Menu, MenuItem, MenuPopover, MenuSeparator, MenuShortcut, MenuTrigger } from '@/components/ui/menu'
import { Select, SelectItem, SelectList, SelectPopover, SelectTrigger } from '@/components/ui/select'

const meta = {
  title: 'Components/Menu',
  component: Menu,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
**use for** secondary actions on a thing (row "more", pane overflow). items take an icon and a \`MenuShortcut\`.
destructive items go last, after a separator, with \`variant="danger"\`.

\`Select\` picks one value in a form. it's composed the same way: trigger, popover, list, items.`,
      },
    },
  },
} satisfies Meta<typeof Menu>
export default meta
type Story = StoryObj<typeof meta>

export const RowMenu: Story = {
  render: () => (
    <MenuTrigger>
      <Button size="icon" variant="ghost" aria-label="More"><Ellipsis /></Button>
      <MenuPopover>
        <Menu aria-label="Track actions">
          <MenuItem id="next"><ListPlus />Play next<MenuShortcut>⇧N</MenuShortcut></MenuItem>
          <MenuItem id="add"><Plus />Add to playlist…</MenuItem>
          <MenuItem id="album"><Disc3 />Go to album</MenuItem>
          <MenuSeparator />
          <MenuItem id="remove" variant="danger"><Trash2 />Remove from playlist</MenuItem>
        </Menu>
      </MenuPopover>
    </MenuTrigger>
  ),
}

export const SelectField: Story = {
  name: 'Select',
  render: () => (
    <Select defaultSelectedKey="opus160" className="w-70">
      <Label>Transcode</Label>
      <SelectTrigger />
      <SelectPopover>
        <SelectList>
          <SelectItem id="orig">Original</SelectItem>
          <SelectItem id="opus160">Opus 160k</SelectItem>
          <SelectItem id="opus96">Opus 96k</SelectItem>
          <SelectItem id="mp3" isDisabled>MP3 320k</SelectItem>
        </SelectList>
      </SelectPopover>
    </Select>
  ),
}
