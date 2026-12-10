import { useState } from 'react'
import type { Meta } from '@storybook/react-vite'
import { ChevronLeft, Ellipsis, Plus, RefreshCw, SlidersHorizontal, X } from 'lucide-react'
import { StatusDot } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Chip, ChipCount, ChipGroup } from '@/components/ui/chip'
import { Fact, FactLabel, FactValue, Facts } from '@/components/ui/facts'
import { Item, ItemActions, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { Log, LogLevel, LogLine, LogMessage, LogTime } from '@/components/ui/log'
import { Page, PageActions, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import { Progress, ProgressTrack } from '@/components/ui/progress'
import { MobileBody, MobileDock, MobileHeader, MobileHeaderBack, MobileHeaderTitle, MobileShell, Shell, ShellAside } from '@/components/ui/shell'
import { Tab, TabList, Tabs } from '@/components/ui/tabs'
import { ActionBar, ActionBarButton, SelectionBar, SelectionCount } from '@/components/ui/toolbar'
import { logs, manageNav } from '../../mocks/data'
import { AppSidebar, AppStatus, AppTabBar, Dock, Screen, desktop, phone, type ScreenArgs } from '../frame'

const jobs = [
  { id: 'j1', title: 'Tarn & Scree · Kaitiaki', detail: 'lidarr · 6 of 10 tracks · 4.1 MB/s', value: 62, bad: false },
  { id: 'j2', title: 'Ana Kerei · Hui (deluxe)', detail: 'search · 2 of 14 · 1.2 MB/s', value: 18, bad: false },
  { id: 'j3', title: 'Low Saddle · Night rivers', detail: '403 from source · retry 2/5 in 4m', value: 40, bad: true },
]

function Filters() {
  return (
    <ChipGroup aria-label="Source" defaultSelectedKeys={['all']} data-scroll className="touch:px-4">
      <Chip id="all">All</Chip><Chip id="lidarr">Lidarr <ChipCount>1</ChipCount></Chip><Chip id="search">Search <ChipCount>2</ChipCount></Chip>
    </ChipGroup>
  )
}

function Queue({ selected, onClear, bar }: { selected: Set<string>; onClear: () => void; bar: boolean }) {
  return (
    <Tabs>
      <Pane>
        <PaneLabel>
          <TabList variant="line" aria-label="Downloads">
            <Tab id="active">active · 3</Tab><Tab id="done">done · 128</Tab><Tab id="failed">failed · 1</Tab>
          </TabList>
        </PaneLabel>
        <PaneContent className="gap-2">
          {bar && selected.size > 0 && (
            <SelectionBar aria-label={`${selected.size} selected`}>
              <SelectionCount>{selected.size} selected</SelectionCount>
              <Button size="sm" variant="ghost"><RefreshCw />Retry</Button>
              <Button size="sm" variant="ghost" className="text-love"><X />Cancel</Button>
              <Button size="icon-sm" variant="ghost" aria-label="Clear selection" className="ml-auto" onPress={onClear}><X /></Button>
            </SelectionBar>
          )}
          <div>
            {jobs.map((j) => (
              <Item key={j.id} size="status" className="relative" data-selected={selected.has(j.id) || undefined}>
                <StatusDot tone={j.bad ? 'bad' : 'accent'} />
                <ItemContent><ItemTitle>{j.title}</ItemTitle><ItemDescription data-tone={j.bad ? 'bad' : undefined}>{j.detail}</ItemDescription></ItemContent>
                <ItemActions><Button size="icon" variant="ghost" aria-label={`More for ${j.title}`}><Ellipsis /></Button></ItemActions>
                <Progress value={j.value} aria-label={j.title} data-tone={j.bad ? 'bad' : undefined} className="absolute inset-x-0 -bottom-px">
                  <ProgressTrack className="bg-transparent" />
                </Progress>
              </Item>
            ))}
          </div>
        </PaneContent>
      </Pane>
    </Tabs>
  )
}

function Downloads({ density }: ScreenArgs) {
  const [selected, setSelected] = useState(new Set(['j3']))
  const clear = () => setSelected(new Set())
  return (
    <Screen
      density={density}
      desktop={
        <Shell className="[--spacing-aside:380px]">
          <AppSidebar groups={manageNav(true)} current="downloads" />
          <Page aria-label="Downloads">
            <PageHeader>
              <PageHeading><PageTitle>Downloads</PageTitle><PageDescription>3 running · 1 failed · 2 workers</PageDescription></PageHeading>
              <PageActions><Button><SlidersHorizontal />Settings</Button><Button variant="primary"><Plus />Request</Button></PageActions>
            </PageHeader>
            <PageBody><Filters /><Queue selected={selected} onClear={clear} bar /></PageBody>
          </Page>
          <ShellAside>
            <Pane tone="bad" className="flex-1">
              <PaneLabel>night rivers · failed</PaneLabel>
              <PaneContent className="gap-4">
                <Facts>
                  {[['source', 'search · bandcamp'], ['requested', 'ana · 22:24'], ['attempts', '2 of 5'], ['next', 'in 4 min'], ['target', '/music/Low Saddle/Night rivers']].map(([k, v]) => (
                    <Fact key={k}><FactLabel>{k}</FactLabel><FactValue>{v}</FactValue></Fact>
                  ))}
                </Facts>
                <div className="flex gap-2"><Button><RefreshCw />Retry now</Button><Button variant="ghost" className="text-love"><X />Cancel</Button></div>
                <Log aria-label="Job log" className="-mx-5 border-t border-line pt-2">
                  {logs.filter((l) => l.source === 'download' || l.source === 'jobs').map((e) => (
                    <LogLine key={e.id} level={e.level}><LogTime>{e.at}</LogTime><LogLevel>{e.level}</LogLevel><LogMessage>{e.message}</LogMessage></LogLine>
                  ))}
                </Log>
              </PaneContent>
            </Pane>
          </ShellAside>
          <AppStatus>2 workers · 5.3 MB/s</AppStatus>
        </Shell>
      }
      touch={
        <MobileShell>
          <MobileHeader>
            <MobileHeaderBack aria-label="Back"><ChevronLeft /></MobileHeaderBack>
            <MobileHeaderTitle>Downloads</MobileHeaderTitle>
            <Button size="icon" variant="ghost" aria-label="Request"><Plus /></Button>
          </MobileHeader>
          <MobileBody><Filters /><Queue selected={selected} onClear={clear} bar={false} /></MobileBody>
          {selected.size > 0 ? (
            <ActionBar aria-label="Selected downloads">
              <ActionBarButton><RefreshCw />retry</ActionBarButton>
              <ActionBarButton variant="danger"><X />cancel</ActionBarButton>
            </ActionBar>
          ) : (
            <><MobileDock><Dock /></MobileDock><AppTabBar current="you" /></>
          )}
        </MobileShell>
      }
    />
  )
}

const meta = { title: 'Screens/Admin/Downloads', component: Downloads, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Downloads>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
