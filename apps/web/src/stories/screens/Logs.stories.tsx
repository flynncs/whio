import type { Meta } from '@storybook/react-vite'
import { ChevronLeft, Download, Filter, Pause } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Chip, ChipCount, ChipGroup } from '@/components/ui/chip'
import { Input } from '@/components/ui/field'
import { Kbd } from '@/components/ui/kbd'
import { Log, LogLevel, LogLine, LogMessage, LogSource, LogTime } from '@/components/ui/log'
import { Page, PageActions, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneLabel } from '@/components/ui/pane'
import { SearchField } from '@/components/ui/search-field'
import { MobileBody, MobileDock, MobileHeader, MobileHeaderBack, MobileHeaderTitle, MobileShell, Shell } from '@/components/ui/shell'
import { logs, manageNav } from '../../mocks/data'
import { AppSidebar, AppStatus, AppTabBar, Dock, Screen, desktop, phone, type ScreenArgs } from '../frame'

function Body() {
  return (
    <>
      <div className="flex flex-col gap-3 touch:px-4">
        <div className="flex gap-2">
          <SearchField aria-label="Filter logs" trailing={<Kbd>/</Kbd>} className="flex-1"><Input placeholder="Filter · source:download level:err" /></SearchField>
          <Button><Filter />Saved filters</Button>
        </div>
        <ChipGroup aria-label="Levels" selectionMode="multiple" defaultSelectedKeys={['info', 'ok', 'warn', 'err']} data-scroll>
          <Chip id="info">info</Chip><Chip id="ok">ok</Chip><Chip id="warn">warn <ChipCount>2</ChipCount></Chip><Chip id="err">err <ChipCount>1</ChipCount></Chip>
        </ChipGroup>
      </div>
      <Pane surface="well" tone="accent" className="min-h-0 flex-1">
        <PaneLabel>live · following</PaneLabel>
        <Log aria-label="Logs" className="flex-1 py-3">
          {[...logs, ...logs].map((e, i) => (
            <LogLine key={`${e.id}-${i}`} level={e.level} data-selected={i === 22 || undefined}>
              <LogTime>{e.at}</LogTime><LogLevel>{e.level}</LogLevel><LogSource>{e.source}</LogSource><LogMessage>{e.message}</LogMessage>
            </LogLine>
          ))}
        </Log>
      </Pane>
    </>
  )
}

function Logs({ density }: ScreenArgs) {
  return (
    <Screen
      density={density}
      desktop={
        <Shell>
          <AppSidebar groups={manageNav(true)} current="logs" />
          <Page aria-label="Logs">
            <PageHeader>
              <PageHeading><PageTitle>Logs</PageTitle><PageDescription>server, jobs and facades · kept 14 days</PageDescription></PageHeading>
              <PageActions><Button size="icon" aria-label="Pause"><Pause /></Button><Button><Download />Export</Button></PageActions>
            </PageHeader>
            <PageBody><Body /></PageBody>
          </Page>
          <AppStatus>following · 16 lines/min</AppStatus>
        </Shell>
      }
      touch={
        <MobileShell>
          <MobileHeader>
            <MobileHeaderBack aria-label="Back"><ChevronLeft /></MobileHeaderBack>
            <MobileHeaderTitle>Logs</MobileHeaderTitle>
            <Button size="icon" variant="ghost" aria-label="Export"><Download /></Button>
          </MobileHeader>
          <MobileBody><Body /></MobileBody>
          <MobileDock><Dock /></MobileDock>
          <AppTabBar current="you" />
        </MobileShell>
      }
    />
  )
}

const meta = { title: 'Screens/Admin/Logs', component: Logs, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Logs>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
