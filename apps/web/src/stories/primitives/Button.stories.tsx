import type { Meta, StoryObj } from '@storybook/react-vite'
import { Button, IconButton, iconNames } from '@ui'
import { BothDensities, Spec, Stack } from '../kit'

const meta = {
  title: 'Primitives/Button',
  component: Button,
  tags: ['autodocs'],
  args: { children: 'Save changes', variant: 'default', size: 'md' },
  argTypes: { icon: { control: 'select', options: iconNames } },
  parameters: {
    docs: {
      description: {
        component: `
**use for** any action. one \`primary\` per view, placed last in its row.

- \`primary\` the one thing this view is for (save, create, play).
- \`default\` everything else in a toolbar or footer.
- \`ghost\` quiet actions inside rows, panes and headers. \`tone="danger"\` tints it.
- \`danger\` only in a confirm dialog, never in a toolbar.

**sizes** sm 26 · md 32 · lg 40. every control in a row shares one size. touch density grows them (sm 32, md/lg 44).

**don't** mix sizes in a row, put a Badge next to buttons, or style a raw \`<button>\`.`,
      },
    },
  },
} satisfies Meta<typeof Button>
export default meta
type Story = StoryObj<typeof meta>

export const Playground: Story = {}

export const Variants: Story = {
  render: () => (
    <Stack>
      <Spec title="variants" note="primary goes last in its row. danger is for confirm dialogs only.">
        <Button variant="ghost">Cancel</Button>
        <Button>Export</Button>
        <Button variant="danger">Revoke</Button>
        <Button variant="primary" icon="plus">New playlist</Button>
      </Spec>
      <Spec title="ghost, danger tone" note="for destructive actions inside rows and headers.">
        <Button variant="ghost" icon="trash" tone="danger">Remove</Button>
      </Spec>
      <Spec title="disabled">
        <Button isDisabled>Export</Button>
        <Button variant="primary" isDisabled>Save</Button>
      </Spec>
    </Stack>
  ),
}

export const Sizes: Story = {
  render: () => (
    <Stack>
      {(['sm', 'md', 'lg'] as const).map((s) => (
        <Spec key={s} title={`${s} · ${s === 'sm' ? 26 : s === 'md' ? 32 : 40}px`}>
          <Button size={s} variant="ghost">Cancel</Button>
          <Button size={s} icon="download">Download</Button>
          <IconButton size={s} icon="more" label="More" variant="default" />
          <Button size={s} variant="primary" icon="play">Play</Button>
        </Spec>
      ))}
    </Stack>
  ),
}

export const IconButtons: Story = {
  name: 'IconButton',
  parameters: { docs: { description: { story: 'icon-only. `label` is required: it is the accessible name and the tooltip. add `shortcut` when one exists.' } } },
  render: () => (
    <Spec title="ghost (default) · default · with shortcut">
      <IconButton icon="heart" label="Love" />
      <IconButton icon="more" label="More" variant="default" />
      <IconButton icon="search" label="Search" shortcut="/" />
      <IconButton icon="trash" label="Delete" tone="danger" />
    </Spec>
  ),
}

export const Touch: Story = {
  render: () => (
    <BothDensities>
      <div style={{ display: 'flex', gap: 8, padding: 12 }}>
        <Button variant="ghost">Cancel</Button>
        <IconButton icon="more" label="More" variant="default" />
        <Button variant="primary">Save</Button>
      </div>
    </BothDensities>
  ),
}
