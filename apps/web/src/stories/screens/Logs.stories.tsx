import type { Meta } from '@storybook/react-vite'
import { AppShell, Button, ChipGroup, IconButton, LogView, MobileHeader, Page, PageHeader, Pane, SearchField } from '@ui'
import { logs, manageNav } from '../../mocks/data'
import { desktop, dock, phone, side, status, type ScreenArgs } from './frame'

function Logs({ density }: ScreenArgs) {
  const tools = (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12, padding: density === 'touch' ? '0 16px' : 0 }}>
      <div style={{ display: 'flex', gap: 8 }}><div style={{ flex: 1 }}><SearchField aria-label="Filter logs" placeholder="Filter · source:download level:err" shortcut="/" /></div><Button icon="filter">Saved filters</Button></div>
      <ChipGroup aria-label="Levels" selectionMode="multiple" scroll items={[{ id: 'info', label: 'info' }, { id: 'ok', label: 'ok' }, { id: 'warn', label: 'warn', count: 2 }, { id: 'err', label: 'err', count: 1 }]} defaultSelectedKeys={['info', 'ok', 'warn', 'err']} />
    </div>
  )
  const view = <Pane label="live · following" well tone="accent" className="w-grow"><LogView entries={[...logs, ...logs].map((l, i) => ({ ...l, id: `${l.id}-${i}` }))} selectedId="l6-6" /></Pane>
  return (
    <AppShell density={density}
      sidebar={side(manageNav(true), 'logs')}
      main={<Page label="Logs" header={<PageHeader title="Logs" description="server, jobs and facades · kept 14 days" actions={<><IconButton icon="pause" label="Pause" shortcut="p" variant="default" /><Button icon="download">Export</Button></>} />}>{tools}{view}</Page>}
      status={status('following · 16 lines/min')}
      touch={{ tab: 'you', header: <MobileHeader back="back" title="Logs" actions={<IconButton icon="download" label="Export" />} />, body: <>{tools}{view}</>, dock }}
    />
  )
}

const meta = { title: 'Screens/Admin/Logs', component: Logs, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Logs>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
