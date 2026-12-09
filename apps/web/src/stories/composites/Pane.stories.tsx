import type { Meta, StoryObj } from '@storybook/react-vite'
import { Facts, MediaRow, Pane, StatusRow } from '@ui'
import { cover } from '../../mocks/data'
import { BothDensities } from '../kit'

const meta = {
  title: 'Composites/Pane',
  component: Pane,
  tags: ['autodocs'],
  args: { label: 'recently added' },
  parameters: {
    docs: {
      description: {
        component: `
the building block of every screen. a 1px hairline box with a mono label sitting on its top line. tabs and one text action can sit on the line too.

- \`tone\` accent marks the pane the user is acting in (the editor, the player). bad marks a pane with a problem.
- \`well\` darkens the inside for logs and code.
- \`wash\` tints it with the playing album's wash.
- \`pad\` / \`gap\` take token values only.

on touch a pane becomes a full-bleed section with only a top line, same props.

**don't** nest panes, or put a heading inside a pane that already has a label.`,
      },
    },
  },
} satisfies Meta<typeof Pane>
export default meta
type Story = StoryObj<typeof meta>

const rows = (
  <>
    <MediaRow cover={cover(2)} title="Kererū" subtitle="Mossbank · 2024" trailing={<span className="w-num">4:12</span>} />
    <MediaRow cover={cover(4)} title="Braided" subtitle="Tidewater · 2023" trailing={<span className="w-num">3:58</span>} />
    <MediaRow cover={cover(6)} title="Ridge" subtitle="Hut · 2025" trailing={<span className="w-num">5:01</span>} />
  </>
)

export const Basic: Story = { args: { children: rows, action: { label: 'see all' } } }

export const Variants: Story = {
  render: () => (
    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 24, maxWidth: 900 }}>
      <Pane label="tabs on the line" tabs={[{ id: 'a', label: 'albums' }, { id: 't', label: 'tracks' }]} selectedTab="a">{rows}</Pane>
      <Pane label="accent · editing" tone="accent">{rows}</Pane>
      <Pane label="bad · connector down" tone="bad">
        <StatusRow tone="bad" title="last.fm" detail="401 token expired" detailTone="bad" />
      </Pane>
      <Pane label="well · raw" well>
        <Facts items={[['path', '/music'], ['files', '41,208'], ['size', '1.2 TB']]} />
      </Pane>
    </div>
  ),
}

export const Touch: Story = { args: { children: rows }, render: (a) => <BothDensities><Pane {...a} /></BothDensities> }
