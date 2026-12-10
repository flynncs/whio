import type { Meta, StoryObj } from '@storybook/react-vite'
import { Checkbox } from '@/components/ui/checkbox'
import { Label } from '@/components/ui/field'
import { Radio, RadioGroup } from '@/components/ui/radio-group'
import { Switch, SwitchDescription, SwitchLabel } from '@/components/ui/switch'
import { BothDensities, Spec, Stack } from '../kit'

const meta = {
  title: 'Components/Toggles',
  component: Switch,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
- \`Switch\` a setting that applies straight away. label left, switch right.
- \`Checkbox\` a choice that's saved with a form, and row selection (\`slot="selection"\`).
- \`RadioGroup\` one of up to five options, all visible. more than that, use Select.`,
      },
    },
  },
} satisfies Meta<typeof Switch>
export default meta
type Story = StoryObj<typeof meta>

const all = (
  <Stack className="w-90 gap-5">
    <Switch defaultSelected>
      <SwitchLabel>Scrobble to last.fm <SwitchDescription>after half the track</SwitchDescription></SwitchLabel>
    </Switch>
    <Switch><SwitchLabel>Gapless</SwitchLabel></Switch>
    <Checkbox defaultSelected>Keep originals</Checkbox>
    <Checkbox isIndeterminate>Some tracks</Checkbox>
    <RadioGroup defaultValue="album">
      <Label>Replay gain</Label>
      <Radio value="off">Off</Radio><Radio value="track">Track</Radio><Radio value="album">Album</Radio>
    </RadioGroup>
  </Stack>
)

export const All: Story = { render: () => <Spec title="switch · checkbox · radio">{all}</Spec> }
export const Touch: Story = { render: () => <BothDensities><div className="p-3">{all}</div></BothDensities> }
