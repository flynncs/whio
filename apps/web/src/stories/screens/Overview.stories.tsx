import type { Meta } from '@storybook/react-vite'
import { ChevronLeft, Plus, RefreshCw } from 'lucide-react'
import { StatusDot } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/field'
import { Item, ItemActions, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { Log, LogLevel, LogLine, LogMessage, LogSource, LogTime } from '@/components/ui/log'
import { Columns, Page, PageActions, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneAction, PaneContent, PaneLabel } from '@/components/ui/pane'
import { Progress, ProgressHeader, ProgressTrack, ProgressValue } from '@/components/ui/progress'
import { MobileBody, MobileDock, MobileHeader, MobileHeaderBack, MobileHeaderTitle, MobileShell, Shell } from '@/components/ui/shell'
import { Stat, StatDelta, StatLabel, StatValue, Stats } from '@/components/ui/stat'
import { logs, manageNav } from '../../mocks/data'
import { AppSidebar, AppStatus, AppTabBar, Dock, Screen, desktop, phone, type ScreenArgs } from '../frame'

const connectors = [
  { name: 'Lidarr', detail: 'synced 2 min ago', ok: true }, { name: 'Pocket ID', detail: 'oidc · 4 users', ok: true },
  { name: 'last.fm', detail: '401 token expired · 3 scrobbles queued', ok: false }, { name: 'LRCLIB', detail: 'lyrics · 92% matched', ok: true },
]

function Body() {
  return (
    <>
      <Pane>
        <PaneLabel>server</PaneLabel>
        <Stats>
          <Stat><StatLabel>tracks</StatLabel><StatValue>41,208</StatValue><StatDelta>+112 this week</StatDelta></Stat>
          <Stat><StatLabel>listeners</StatLabel><StatValue>4</StatValue><StatDelta>2 playing now</StatDelta></Stat>
          <Stat><StatLabel>downloads</StatLabel><StatValue>3</StatValue><StatDelta data-tone="bad">1 failed</StatDelta></Stat>
          <Stat><StatLabel>disk</StatLabel><StatValue>1.2 TB</StatValue><StatDelta>71% of 1.7 TB</StatDelta></Stat>
        </Stats>
      </Pane>
      <Columns>
        <Pane>
          <PaneLabel>connectors</PaneLabel>
          <PaneAction>manage</PaneAction>
          <PaneContent>
            {connectors.map((c) => (
              <Item key={c.name} size="status">
                <StatusDot tone={c.ok ? 'ok' : 'bad'} />
                <ItemContent><ItemTitle>{c.name}</ItemTitle><ItemDescription data-tone={c.ok ? undefined : 'bad'}>{c.detail}</ItemDescription></ItemContent>
                {!c.ok && <ItemActions><Button size="sm">Reconnect</Button></ItemActions>}
              </Item>
            ))}
          </PaneContent>
        </Pane>
        <Pane>
          <PaneLabel>downloads · 3</PaneLabel>
          <PaneAction>open</PaneAction>
          <PaneContent className="gap-3.5 touch:px-4 touch:pb-4">
            <Progress value={62}><ProgressHeader><Label>Tarn & Scree · Kaitiaki</Label><ProgressValue /></ProgressHeader><ProgressTrack /></Progress>
            <Progress value={18}><ProgressHeader><Label>Ana Kerei · Hui (deluxe)</Label><ProgressValue /></ProgressHeader><ProgressTrack /></Progress>
            <Progress value={40} data-tone="bad"><ProgressHeader><Label>Low Saddle · Night rivers</Label><ProgressValue>403 · retry in 4m</ProgressValue></ProgressHeader><ProgressTrack /></Progress>
          </PaneContent>
        </Pane>
      </Columns>
      <Pane surface="well">
        <PaneLabel>recent activity</PaneLabel>
        <PaneAction>all logs</PaneAction>
        <Log aria-label="Recent activity" className="py-3">
          {logs.slice(0, 8).map((e) => (
            <LogLine key={e.id} level={e.level}><LogTime>{e.at}</LogTime><LogLevel>{e.level}</LogLevel><LogSource>{e.source}</LogSource><LogMessage>{e.message}</LogMessage></LogLine>
          ))}
        </Log>
      </Pane>
    </>
  )
}

function Overview({ density }: ScreenArgs) {
  return (
    <Screen
      density={density}
      desktop={
        <Shell>
          <AppSidebar groups={manageNav(true)} current="overview" />
          <Page aria-label="Overview">
            <PageHeader>
              <PageHeading><PageTitle>Overview</PageTitle><PageDescription>whio 0.14 · up 12 days · last scan 4 min ago</PageDescription></PageHeading>
              <PageActions><Button><RefreshCw />Rescan</Button><Button variant="primary"><Plus />Invite</Button></PageActions>
            </PageHeader>
            <PageBody><Body /></PageBody>
          </Page>
          <AppStatus>scan idle · 3 jobs · 2 workers</AppStatus>
        </Shell>
      }
      touch={
        <MobileShell>
          <MobileHeader>
            <MobileHeaderBack aria-label="Back"><ChevronLeft /></MobileHeaderBack>
            <MobileHeaderTitle>Overview</MobileHeaderTitle>
            <Button size="icon" variant="ghost" aria-label="Rescan"><RefreshCw /></Button>
          </MobileHeader>
          <MobileBody><Body /></MobileBody>
          <MobileDock><Dock /></MobileDock>
          <AppTabBar current="you" />
        </MobileShell>
      }
    />
  )
}

const meta = { title: 'Screens/Admin/Overview', component: Overview, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Overview>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
