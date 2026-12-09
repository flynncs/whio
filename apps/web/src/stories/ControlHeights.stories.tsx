import type { Meta, StoryObj } from '@storybook/react-vite'
import { Badge, Button, ChipGroup, IconButton, SearchField, Select } from '@ui'
import { BothDensities, Spec, Stack } from './kit'

const meta = {
  title: 'Foundations/Control heights',
  parameters: {
    docs: {
      description: {
        component: `
**the rule:** every control in a row shares one height. sm 26 · md 32 · lg 40 · touch 44 (touch sm 32). chips 26, 32 on touch. badges are 18 and only sit inline with text, never among controls.`,
      },
    },
  },
} satisfies Meta
export default meta

export const Rule: StoryObj = {
  render: () => (
    <Stack>
      <Spec title="right · one height" note="search, select, buttons and icon buttons all at md (32).">
        <div style={{ width: 240 }}><SearchField aria-label="Search" placeholder="Search" shortcut="/" /></div>
        <div style={{ width: 160 }}><Select label="" options={[{ id: 'a', label: 'All levels' }]} defaultSelectedKey="a" /></div>
        <IconButton icon="refresh" label="Refresh" variant="default" />
        <Button>Export</Button>
        <Button variant="primary" icon="plus">New</Button>
      </Spec>
      <Spec title="right · chips are their own row">
        <ChipGroup aria-label="Downloads filter" items={[{ id: 'a', label: 'All' }, { id: 'f', label: 'Failed', count: 1 }]} defaultSelectedKeys={['a']} />
      </Spec>
      <Spec title="wrong · badge among buttons" note="this is what the SelectionBar replaces. never do this.">
        <div style={{ opacity: 0.6, display: 'flex', gap: 8, alignItems: 'center' }}>
          <Badge tone="accent">2 selected</Badge><Button size="sm">Retry</Button><Button size="lg">Cancel</Button>
        </div>
      </Spec>
      <BothDensities>
        <div style={{ display: 'flex', gap: 8, padding: 12 }}><IconButton icon="more" label="More" variant="default" /><Button>Export</Button><Button variant="primary">New</Button></div>
      </BothDensities>
    </Stack>
  ),
}
