import type { Meta, StoryObj } from '@storybook/react-vite'
import { TabPanel, Tabs } from '@ui'

const meta = {
  title: 'Primitives/Tabs',
  component: Tabs,
  tags: ['autodocs'],
  args: {
    items: [{ id: 'active', label: 'Active', count: 3 }, { id: 'done', label: 'Done', count: 128 }, { id: 'failed', label: 'Failed', count: 1, tone: 'bad' }],
    defaultSelectedKey: 'active',
  },
  parameters: {
    docs: {
      description: {
        component: `
**use for** switching between views of the same thing. mono, lowercase, counts inline, \`tone="bad"\` on a count that needs attention.

inside a \`Pane\`, pass \`tabs\` to the pane instead so they sit on its top line.`,
      },
    },
  },
} satisfies Meta<typeof Tabs>
export default meta
type Story = StoryObj<typeof meta>

export const Playground: Story = {
  render: (a) => (
    <Tabs {...a}>
      <TabPanel id="active"><p className="w-small">3 downloads running</p></TabPanel>
      <TabPanel id="done"><p className="w-small">128 finished</p></TabPanel>
      <TabPanel id="failed"><p className="w-small">1 failed</p></TabPanel>
    </Tabs>
  ),
}
