import type { Meta, StoryObj } from '@storybook/react-vite'
import { Ellipsis } from 'lucide-react'
import { Artwork } from '@/components/ui/artwork'
import { Status, StatusDot } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from '@/components/ui/item'
import { List, ListItem } from '@/components/ui/list'
import { Pane, PaneAction, PaneContent, PaneLabel } from '@/components/ui/pane'
import { ProgressTrack, Progress } from '@/components/ui/progress'
import { cover } from '../../mocks/data'
import { BothDensities, Stack } from '../kit'

const meta = {
  title: 'Components/Pane',
  component: Pane,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
\`\`\`tsx
<Pane>
  <PaneLabel>recently added</PaneLabel>
  <PaneAction>see all</PaneAction>
  <PaneContent>
    <Item>
      <ItemMedia><Artwork src={…} /></ItemMedia>
      <ItemContent><ItemTitle>Kererū</ItemTitle><ItemDescription>Pōkeka · album</ItemDescription></ItemContent>
      <ItemActions>…</ItemActions>
    </Item>
  </PaneContent>
</Pane>
\`\`\`

every screen is built from panes: a 1px hairline box with a mono label on its top line and at most one text action on the right.
\`tone="accent"\` for the thing that needs you, \`tone="bad"\` for errors, \`surface="well"\` for logs, \`surface="wash"\` behind an album header.
on touch a pane becomes a full-bleed section with only its top line.

\`Item\` is a static row. \`List\` + \`ListItem\` is the same row with keyboard nav, selection and actions.`,
      },
    },
  },
} satisfies Meta<typeof Pane>
export default meta
type Story = StoryObj<typeof meta>

const albums = ['Mossbank', 'Kaitiaki', 'Hui', 'Ridge']

export const Rows: Story = {
  render: () => (
    <BothDensities>
      <Stack>
        <Pane>
          <PaneLabel>recently added</PaneLabel>
          <PaneAction>see all</PaneAction>
          <PaneContent>
            {albums.map((a, i) => (
              <Item key={a} data-current={i === 1 || undefined}>
                <ItemMedia><Artwork src={cover(i + 1)} /></ItemMedia>
                <ItemContent><ItemTitle>{a}</ItemTitle><ItemDescription>Pōkeka · album</ItemDescription></ItemContent>
                <ItemActions><span className="font-mono text-cap text-fg3">{i + 1}d</span></ItemActions>
              </Item>
            ))}
          </PaneContent>
        </Pane>
        <Pane tone="bad">
          <PaneLabel>connectors · 1 failing</PaneLabel>
          <PaneContent>
            <Item size="status">
              <StatusDot tone="bad" />
              <ItemContent><ItemTitle>last.fm</ItemTitle><ItemDescription data-tone="bad">401 · token expired</ItemDescription></ItemContent>
              <ItemActions><Button size="sm">Reconnect</Button></ItemActions>
            </Item>
            <Item size="status">
              <StatusDot tone="ok" />
              <ItemContent><ItemTitle>Lidarr</ItemTitle><ItemDescription>synced 4m ago</ItemDescription></ItemContent>
              <ItemActions><Status tone="ok">ok</Status></ItemActions>
            </Item>
            <Item size="status" className="relative">
              <StatusDot tone="accent" />
              <ItemContent><ItemTitle>Kaitiaki</ItemTitle><ItemDescription>downloading · 62%</ItemDescription></ItemContent>
              <Progress value={62} aria-label="Kaitiaki" className="absolute inset-x-0 -bottom-px"><ProgressTrack className="bg-transparent" /></Progress>
            </Item>
          </PaneContent>
        </Pane>
      </Stack>
    </BothDensities>
  ),
}

export const Interactive: Story = {
  name: 'List',
  render: () => (
    <Pane className="w-120">
      <PaneLabel>playlists</PaneLabel>
      <PaneContent>
        <List aria-label="Playlists" selectionMode="single" defaultSelectedKeys={['b']}>
          {['a', 'b', 'c'].map((id, i) => (
            <ListItem key={id} id={id} textValue={`Playlist ${id}`}>
              <Artwork src={cover(i + 5)} />
              <ItemContent><ItemTitle>{['Late drives', 'Hut playlist', 'Rain'][i]}</ItemTitle><ItemDescription>{[64, 22, 18][i]} tracks</ItemDescription></ItemContent>
              <Button size="icon-sm" variant="ghost" aria-label="More"><Ellipsis /></Button>
            </ListItem>
          ))}
        </List>
      </PaneContent>
    </Pane>
  ),
}

export const Surfaces: Story = {
  render: () => (
    <div className="grid grid-cols-3 gap-6">
      <Pane tone="accent"><PaneLabel>needs you · 2</PaneLabel><PaneContent className="text-small">accent</PaneContent></Pane>
      <Pane surface="well"><PaneLabel>logs</PaneLabel><PaneContent className="font-mono text-num">well</PaneContent></Pane>
      <Pane surface="wash" className="[--wash:#12190d]"><PaneLabel>album</PaneLabel><PaneContent className="h-30 text-small">wash</PaneContent></Pane>
    </div>
  ),
}
