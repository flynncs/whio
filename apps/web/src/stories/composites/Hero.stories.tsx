import type { Meta, StoryObj } from '@storybook/react-vite'
import { AlbumTheme, Button, Hero, IconButton, PageHeader } from '@ui'
import { cover, moss } from '../../mocks/data'
import { BothDensities, Stack } from '../kit'

const meta = {
  title: 'Composites/Headers',
  component: Hero,
  tags: ['autodocs'],
  args: {
    cover: cover(2), eyebrow: 'album · 2024', title: 'Mossbank', by: 'Tidewater', byCover: cover(5),
    facts: [['tracks', '11'], ['length', '46 min'], ['format', 'flac 24/48']],
    actions: <><Button variant="primary" icon="play">Play</Button><Button icon="shuffle">Shuffle</Button><IconButton icon="heartOutline" label="Love" variant="default" /><IconButton icon="more" label="More" variant="default" /></>,
  },
  parameters: {
    docs: {
      description: {
        component: `
- \`Hero\` top of album, artist and playlist pages. cover, mono eyebrow, title, by-line, facts, one row of md actions with play first.
- \`PageHeader\` top of every other page: h2, one line of context, md actions with the primary last.

all actions in a header share one size.`,
      },
    },
  },
} satisfies Meta<typeof Hero>
export default meta
type Story = StoryObj<typeof meta>

export const Album: Story = { render: (a) => <AlbumTheme theme={moss}><BothDensities><Hero {...a} /></BothDensities></AlbumTheme> }

export const Page: Story = {
  render: () => (
    <Stack>
      <PageHeader title="Facade accounts" description="Passwords for Subsonic and Jellyfin apps. Each app gets its own, so you can revoke one without the rest." actions={<><Button>Export</Button><Button variant="primary" icon="plus">New account</Button></>} />
    </Stack>
  ),
}
