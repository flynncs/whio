import type { Meta, StoryObj } from '@storybook/react-vite'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import { Tab, TabCount, TabList, TabPanel, Tabs } from '@/components/ui/tabs'
import { Spec, Stack } from '../kit'

const meta = {
  title: 'Components/Tabs',
  component: Tabs,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
\`\`\`tsx
<Tabs>
  <TabList aria-label="Downloads">
    <Tab id="active">Active <TabCount>3</TabCount></Tab>
    <Tab id="failed" data-tone="bad">Failed <TabCount>1</TabCount></Tab>
  </TabList>
  <TabPanel id="active">…</TabPanel>
</Tabs>
\`\`\`

**use for** views of the same thing. inside a pane, put a \`TabList variant="line"\` in the \`PaneLabel\` so the tabs sit on the pane's top line.`,
      },
    },
  },
} satisfies Meta<typeof Tabs>
export default meta
type Story = StoryObj<typeof meta>

export const Default: Story = {
  render: () => (
    <Stack>
      <Spec title="page tabs">
        <Tabs className="w-120">
          <TabList aria-label="Downloads">
            <Tab id="active">Active <TabCount>3</TabCount></Tab>
            <Tab id="queued">Queued <TabCount>12</TabCount></Tab>
            <Tab id="failed" data-tone="bad">Failed <TabCount>1</TabCount></Tab>
            <Tab id="done">Done</Tab>
          </TabList>
          <TabPanel id="active" className="py-4 text-small text-fg2">three downloads running</TabPanel>
          <TabPanel id="queued" className="py-4 text-small text-fg2">twelve waiting</TabPanel>
          <TabPanel id="failed" className="py-4 text-small text-fg2">one failed</TabPanel>
          <TabPanel id="done" className="py-4 text-small text-fg2">all done</TabPanel>
        </Tabs>
      </Spec>
      <Spec title="on a pane's top line">
        <Tabs className="w-120">
          <Pane>
            <PaneLabel>
              <TabList variant="line" aria-label="Album">
                <Tab id="tracks">tracks</Tab><Tab id="about">about</Tab><Tab id="credits">credits</Tab>
              </TabList>
            </PaneLabel>
            <PaneContent>
              <TabPanel id="tracks" className="text-small text-fg2">eleven tracks</TabPanel>
              <TabPanel id="about" className="text-small text-fg2">recorded in a woolshed</TabPanel>
              <TabPanel id="credits" className="text-small text-fg2">everyone</TabPanel>
            </PaneContent>
          </Pane>
        </Tabs>
      </Spec>
    </Stack>
  ),
}
