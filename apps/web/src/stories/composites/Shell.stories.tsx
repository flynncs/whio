import type { Meta, StoryObj } from '@storybook/react-vite'
import { IconButton, MediaRow, MobileHeader, Pane, Sidebar, TabBar } from '@ui'
import { cover, listenNav, manageNav } from '../../mocks/data'
import { Spec } from '../kit'

const meta = {
  title: 'Composites/Shell',
  component: Sidebar,
  tags: ['autodocs'],
  args: { groups: listenNav(), current: 'home', user: { name: 'flynn', role: 'admin' } },
  parameters: {
    docs: {
      description: {
        component: `
app chrome. screens are built with \`AppShell\`, which takes a sidebar, main, optional aside (right pane) and status bar on desktop, and a \`touch\` config (tab, header, body, dock) on phones.

- \`Sidebar\` mono group labels, icon links, playlists with covers and counts. admin lives in its own group.
- \`TabBar\` home · library · search · you. admin is under you on touch.
- \`MobileHeader\` back/close/down, a title, up to two icon actions.`,
      },
    },
  },
} satisfies Meta<typeof Sidebar>
export default meta
type Story = StoryObj<typeof meta>

export const Listen: Story = { render: (a) => <div style={{ width: 232, height: 640, display: 'flex' }}><Sidebar {...a} /></div> }
export const Manage: Story = { args: { groups: manageNav(true), current: 'downloads' }, render: Listen.render }

export const Touch: Story = {
  render: () => (
    <div style={{ display: 'flex', gap: 32 }}>
      <Spec title="mobile header + tab bar">
        <div data-density="touch" style={{ width: 390, border: '1px solid var(--line)' }}>
          <MobileHeader back="back" title="Late drives" actions={<IconButton icon="more" label="More" />} />
          <Pane><MediaRow cover={cover(8)} title="Kererū" subtitle="Mossbank" /></Pane>
          <TabBar current="library" />
        </div>
      </Spec>
    </div>
  ),
}
