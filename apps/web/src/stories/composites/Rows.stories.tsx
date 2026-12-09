import type { Meta, StoryObj } from '@storybook/react-vite'
import { Badge, Button, IconButton, MediaRow, Pane, StatusRow } from '@ui'
import { cover } from '../../mocks/data'
import { BothDensities } from '../kit'

const meta = {
  title: 'Composites/Rows',
  component: MediaRow,
  tags: ['autodocs'],
  args: { cover: cover(3), title: 'Mossbank', subtitle: 'album · 2024 · 11 tracks', trailing: <IconButton icon="more" label="More" /> },
  parameters: {
    docs: {
      description: {
        component: `
- \`MediaRow\` art, title, mono subtitle, trailing slot. for lists of albums, artists (\`round\`), playlists, queue and search results. \`current\` marks the playing item.
- \`StatusRow\` dot, title, mono detail, one action. for connectors, devices, sessions, jobs.

rows are 44 tall on desktop, 56 on touch. one trailing control at most, usually a ghost IconButton.`,
      },
    },
  },
} satisfies Meta<typeof MediaRow>
export default meta
type Story = StoryObj<typeof meta>

export const Media: Story = {}

export const Lists: Story = {
  render: () => (
    <BothDensities>
      <Pane label="media rows">
        <MediaRow cover={cover(2)} title="Kererū" subtitle="Mossbank" current trailing={<span className="w-num">1:12</span>} />
        <MediaRow cover={cover(5)} round title="Tidewater" subtitle="artist · 4 albums" />
        <MediaRow cover={cover(8)} title="Late drives" subtitle="playlist · 64 tracks" trailing={<IconButton icon="more" label="More" />} />
      </Pane>
      <Pane label="status rows">
        <StatusRow tone="ok" title="Lidarr" detail="synced 2 min ago" action={<Button size="sm" variant="ghost">Open</Button>} />
        <StatusRow tone="bad" title="last.fm" detail="401 token expired" detailTone="bad" action={<Button size="sm">Reconnect</Button>} />
        <StatusRow tone="warn" title="Old tablet" detail={<>last used 41 days ago <Badge tone="warn">stale</Badge></>} selected />
      </Pane>
    </BothDensities>
  ),
}
