import type { Meta, StoryObj } from '@storybook/react-vite'
import { Inbox, ListPlus, Plus, Trash2, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Empty, EmptyDescription, EmptyIcon, EmptyTitle } from '@/components/ui/empty'
import { Fact, FactLabel, FactValue, Facts } from '@/components/ui/facts'
import { Log, LogLevel, LogLine, LogMessage, LogSource, LogTime } from '@/components/ui/log'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import { Stat, StatDelta, StatLabel, StatValue, Stats } from '@/components/ui/stat'
import { StatusBar, StatusBarItem, StatusBarKey, StatusBarKeys } from '@/components/ui/status-bar'
import { ActionBar, ActionBarButton, SelectionBar, SelectionCount, SelectionHint } from '@/components/ui/toolbar'
import { logs } from '../../mocks/data'
import { BothDensities, Spec, Stack } from '../kit'

const meta = {
  title: 'Components/Data',
  component: Stats,
  tags: ['autodocs'],
  parameters: {
    docs: {
      description: {
        component: `
the admin and status parts: \`Stats\`, \`SelectionBar\` / \`ActionBar\`, \`Log\`, \`Empty\`, \`Facts\` and \`StatusBar\`.`,
      },
    },
  },
} satisfies Meta<typeof Stats>
export default meta
type Story = StoryObj<typeof meta>

export const StatRow: Story = {
  name: 'Stats',
  render: () => (
    <BothDensities>
      <Pane>
        <PaneLabel>library</PaneLabel>
        <Stats>
          <Stat><StatLabel>tracks</StatLabel><StatValue>41,208</StatValue><StatDelta data-tone="ok">+212 this week</StatDelta></Stat>
          <Stat><StatLabel>albums</StatLabel><StatValue>3,412</StatValue><StatDelta>+18</StatDelta></Stat>
          <Stat><StatLabel>disk</StatLabel><StatValue>1.8 TB</StatValue><StatDelta data-tone="bad">91% full</StatDelta></Stat>
          <Stat><StatLabel>listeners</StatLabel><StatValue>4</StatValue><StatDelta>2 now</StatDelta></Stat>
        </Stats>
      </Pane>
    </BothDensities>
  ),
}

export const Selection: Story = {
  render: () => (
    <Stack>
      <Spec title="selection bar · replaces the toolbar while rows are selected" className="block w-180">
        <SelectionBar aria-label="3 selected">
          <SelectionCount>3 selected</SelectionCount>
          <Button size="sm" variant="ghost"><ListPlus />Add to queue</Button>
          <Button size="sm" variant="ghost"><Plus />Add to playlist</Button>
          <Button size="sm" variant="ghost" className="text-love"><Trash2 />Remove</Button>
          <SelectionHint>shift-click for a range</SelectionHint>
          <Button size="icon-sm" variant="ghost" aria-label="Clear selection"><X /></Button>
        </SelectionBar>
      </Spec>
      <Spec title="action bar · the touch form" className="block w-97.5">
        <ActionBar aria-label="Selected tracks">
          <ActionBarButton><ListPlus />queue</ActionBarButton>
          <ActionBarButton><Plus />playlist</ActionBarButton>
          <ActionBarButton variant="danger"><Trash2 />remove</ActionBarButton>
        </ActionBar>
      </Spec>
    </Stack>
  ),
}

export const Logs: Story = {
  render: () => (
    <BothDensities>
      <Pane surface="well">
        <PaneLabel>whio-api</PaneLabel>
        <Log aria-label="whio-api" className="max-h-80 py-3">
          {logs.map((e) => (
            <LogLine key={e.id} level={e.level} data-selected={e.id === 'l6' || undefined}>
              <LogTime>{e.at}</LogTime><LogLevel>{e.level}</LogLevel><LogSource>{e.source}</LogSource><LogMessage>{e.message}</LogMessage>
            </LogLine>
          ))}
        </Log>
      </Pane>
    </BothDensities>
  ),
}

export const EmptyState: Story = {
  name: 'Empty',
  render: () => (
    <Pane className="w-120">
      <PaneLabel>downloads</PaneLabel>
      <PaneContent>
        <Empty>
          <EmptyIcon><Inbox /></EmptyIcon>
          <EmptyTitle>Nothing downloading</EmptyTitle>
          <EmptyDescription>Search for an album that isn't on disk and hit get.</EmptyDescription>
          <Button>Search</Button>
        </Empty>
      </PaneContent>
    </Pane>
  ),
}

export const FactList: Story = {
  name: 'Facts',
  render: () => (
    <Facts>
      {[['job', '#2207'], ['source', 'soulseek'], ['tried', '2 of 5'], ['next', 'in 4m']].map(([k, v]) => <Fact key={k}><FactLabel>{k}</FactLabel><FactValue>{v}</FactValue></Fact>)}
    </Facts>
  ),
}

export const Status: Story = {
  name: 'StatusBar',
  render: () => (
    <StatusBar className="border border-s2">
      <StatusBarItem>scan idle · <b>41,208</b> tracks</StatusBarItem>
      <StatusBarKeys>
        <StatusBarKey keys="/">search</StatusBarKey><StatusBarKey keys="space">play</StatusBarKey><StatusBarKey keys="?">keys</StatusBarKey>
      </StatusBarKeys>
    </StatusBar>
  ),
}
