import type { Meta, StoryObj } from '@storybook/react-vite'
import { Ellipsis, Plus, RefreshCw } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Chip, ChipCount, ChipGroup } from '@/components/ui/chip'
import { Input } from '@/components/ui/field'
import { Kbd } from '@/components/ui/kbd'
import { SearchField } from '@/components/ui/search-field'
import { Select, SelectItem, SelectList, SelectPopover, SelectTrigger } from '@/components/ui/select'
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
        <SearchField aria-label="Search" trailing={<Kbd>/</Kbd>} className="w-60"><Input placeholder="Search" /></SearchField>
        <Select aria-label="Level" defaultSelectedKey="a" className="w-40">
          <SelectTrigger />
          <SelectPopover><SelectList><SelectItem id="a">All levels</SelectItem><SelectItem id="e">Errors</SelectItem></SelectList></SelectPopover>
        </Select>
        <Button size="icon" aria-label="Refresh"><RefreshCw /></Button>
        <Button>Export</Button>
        <Button variant="primary"><Plus />New</Button>
      </Spec>
      <Spec title="right · chips are their own row">
        <ChipGroup aria-label="Downloads filter" defaultSelectedKeys={['a']}><Chip id="a">All</Chip><Chip id="f">Failed <ChipCount>1</ChipCount></Chip></ChipGroup>
      </Spec>
      <Spec title="wrong · badge among buttons" note="this is what the SelectionBar replaces. never do this.">
        <div className="flex items-center gap-2 opacity-60">
          <Badge tone="accent">2 selected</Badge><Button size="sm">Retry</Button><Button size="lg">Cancel</Button>
        </div>
      </Spec>
      <BothDensities>
        <div className="flex gap-2 p-3"><Button size="icon" aria-label="More"><Ellipsis /></Button><Button>Export</Button><Button variant="primary">New</Button></div>
      </BothDensities>
    </Stack>
  ),
}
