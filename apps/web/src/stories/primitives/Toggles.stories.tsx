import type { Meta, StoryObj } from '@storybook/react-vite'
import { Checkbox, Radio, RadioGroup, Switch } from '@ui'
import { BothDensities, Stack } from '../kit'

const meta = {
  title: 'Primitives/Toggles',
  component: Switch,
  tags: ['autodocs'],
  args: { children: 'Scrobble to last.fm', description: 'sends plays after half the track' },
  parameters: {
    docs: {
      description: {
        component: `
- \`Switch\` for a setting that applies at once. label left, switch right, optional one-line description.
- \`Checkbox\` for selection in lists and for choices that apply on save.
- \`RadioGroup\` for one of a few options that should all be visible (≤ 5). more than that, use \`Select\`.`,
      },
    },
  },
} satisfies Meta<typeof Switch>
export default meta
type Story = StoryObj<typeof meta>

export const Playground: Story = {}

export const All: Story = {
  render: () => (
    <BothDensities>
      <div style={{ padding: 12 }}>
        <Stack gap={16}>
          <Switch defaultSelected description="sends plays after half the track">Scrobble to last.fm</Switch>
          <Switch>Show translations</Switch>
          <Checkbox defaultSelected>Include loved tracks</Checkbox>
          <Checkbox isIndeterminate>Select all</Checkbox>
          <RadioGroup label="Replay gain" defaultValue="album">
            <Radio value="off">Off</Radio><Radio value="track">Track</Radio><Radio value="album">Album</Radio>
          </RadioGroup>
        </Stack>
      </div>
    </BothDensities>
  ),
}
