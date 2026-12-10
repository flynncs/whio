import type { Meta, StoryObj } from '@storybook/react-vite'
import { Download, Ellipsis, Heart, Play, Plus, Search, Trash2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Kbd } from '@/components/ui/kbd'
import { Tooltip, TooltipTrigger } from '@/components/ui/tooltip'
import { BothDensities, Spec, Stack } from '../kit'

const meta = {
  title: 'Components/Button',
  component: Button,
  tags: ['autodocs'],
  args: { children: 'Save changes', variant: 'default', size: 'md' },
  parameters: {
    docs: {
      description: {
        component: `
\`\`\`tsx
<Button variant="primary"><Play />Play</Button>
<TooltipTrigger>
  <Button size="icon" variant="ghost" aria-label="Love"><Heart /></Button>
  <Tooltip>Love <Kbd>l</Kbd></Tooltip>
</TooltipTrigger>
\`\`\`

**use for** any action. one \`primary\` per view, placed last in its row.

- \`primary\` the one thing this view is for (save, create, play).
- \`default\` everything else in a toolbar or footer.
- \`ghost\` quiet actions inside rows, panes and headers.
- \`danger\` destructive confirms.

**sizes** sm 26 · md 32 · lg 40, and \`icon-sm\` / \`icon\` / \`icon-lg\` squares. every control in a row shares one size. touch grows them (sm 32, md/lg 44).

icons go in as children. icon-only buttons need an \`aria-label\`, and usually a tooltip.`,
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
      <Spec title="variants" note="primary goes last in its row.">
        <Button variant="ghost">Cancel</Button>
        <Button>Export</Button>
        <Button variant="danger">Revoke</Button>
        <Button variant="primary"><Plus />New playlist</Button>
      </Spec>
      <Spec title="ghost with a danger colour, for remove actions in rows">
        <Button variant="ghost" className="text-love"><Trash2 />Remove</Button>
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
          <Button size={s}><Download />Download</Button>
          <Button size={s === 'sm' ? 'icon-sm' : s === 'md' ? 'icon' : 'icon-lg'} aria-label="More"><Ellipsis /></Button>
          <Button size={s} variant="primary"><Play />Play</Button>
        </Spec>
      ))}
    </Stack>
  ),
}

export const IconOnly: Story = {
  parameters: { docs: { description: { story: 'compose a TooltipTrigger around the button for the name and shortcut.' } } },
  render: () => (
    <Spec title="ghost · default · with tooltip">
      <Button size="icon" variant="ghost" aria-label="Love"><Heart /></Button>
      <Button size="icon" aria-label="More"><Ellipsis /></Button>
      <TooltipTrigger>
        <Button size="icon" variant="ghost" aria-label="Search"><Search /></Button>
        <Tooltip>Search <Kbd>/</Kbd></Tooltip>
      </TooltipTrigger>
    </Spec>
  ),
}

export const Touch: Story = {
  render: () => (
    <BothDensities>
      <div className="flex gap-2 p-3">
        <Button variant="ghost">Cancel</Button>
        <Button size="icon" aria-label="More"><Ellipsis /></Button>
        <Button variant="primary">Save</Button>
      </div>
    </BothDensities>
  ),
}
