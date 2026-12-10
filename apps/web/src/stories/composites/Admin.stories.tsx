import type { Meta, StoryObj } from '@storybook/react-vite'
import { ActionBar, Button, Splash, EmptyState, Facts, LogView, Pane, SecretReveal, SelectionBar, StatStrip, StatusBar } from '@ui'
import { logs } from '../../mocks/data'
import { Spec, Stack } from '../kit'

const meta = {
  title: 'Composites/Admin',
  component: StatStrip,
  tags: ['autodocs'],
  args: {
    stats: [
      { label: 'tracks', value: '41,208', detail: '+112 this week' }, { label: 'listeners', value: '4', detail: '2 now' },
      { label: 'downloads', value: '3', detail: '1 failed', tone: 'bad' }, { label: 'disk', value: '1.2 TB', detail: '71% used' },
    ],
  },
  parameters: {
    docs: {
      description: {
        component: `
pieces used across admin and account screens.

- \`StatStrip\` the row of numbers at the top of a dashboard. 3–5 stats.
- \`SelectionBar\` replaces a toolbar while rows are selected. \`ActionBar\` is its touch form, at the bottom.
- \`SecretReveal\` shows a generated facade password once, with copy.
- \`LogView\` mono log lines with level colour and source.
- \`EmptyState\` icon, one sentence, one action.
- \`StatusBar\` the bottom strip with keyboard hints.
- \`Facts\` key/value pairs, mono keys.`,
      },
    },
  },
} satisfies Meta<typeof StatStrip>
export default meta
type Story = StoryObj<typeof meta>

export const Stats: Story = {}

const bulk = [{ id: 'retry', label: 'Retry', icon: 'refresh' as const }, { id: 'pri', label: 'Prioritise', icon: 'right' as const }, { id: 'cancel', label: 'Cancel', icon: 'x' as const, tone: 'danger' as const }]
export const Selection: Story = {
  render: () => (
    <Stack>
      <Spec title="selectionbar · desktop" width={720}><div style={{ width: 720 }}><SelectionBar count={2} actions={bulk} onClear={() => {}} /></div></Spec>
      <Spec title="actionbar · touch" width={390}><div style={{ width: 390 }}><ActionBar actions={bulk} /></div></Spec>
    </Stack>
  ),
}

export const Secret: Story = {
  render: () => <div style={{ width: 440 }}><Pane label="kitchen speaker · created" tone="accent"><SecretReveal username="flynn-kitchen" secret="vO3t-Qe9m-xK2r-77pa" /></Pane></div>,
}

export const Logs: Story = { render: () => <div style={{ maxWidth: 900 }}><LogView entries={logs.slice(0, 10)} selectedId="l6" /></div> }

export const Empty: Story = {
  render: () => <div style={{ width: 480 }}><Pane label="downloads"><EmptyState icon="download" title="Nothing downloading" body="Requests from search and Lidarr show up here." action={<Button>Open search</Button>} /></Pane></div>,
}

export const Misc: Story = {
  render: () => (
    <Stack>
      <div style={{ width: 360 }}><Facts items={[['format', 'flac 24/48'], ['size', '412 MB'], ['added', '2 Dec 2026'], ['path', '/music/Tidewater/Mossbank']]} /></div>
      <StatusBar keys={[['/', 'search'], ['space', 'play'], ['l', 'love'], ['?', 'all keys']]}>scan idle · 41,208 tracks</StatusBar>
    </Stack>
  ),
}

export const SplashScreen: Story = {
  name: 'Splash',
  parameters: { docs: { description: { story: 'outside the shell: loading (brand only), sign-in, can\'t connect.' } } },
  render: () => <Splash><EmptyState icon="key" title="Sign in to whio" body="You'll sign in with your identity provider, then come straight back here." action={<Button variant="primary">Sign in</Button>} /></Splash>,
}
