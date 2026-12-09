import type { Meta } from '@storybook/react-vite'
import { AppShell, Button, Columns, IconButton, LogView, MobileHeader, Page, PageHeader, Pane, Progress, StatStrip, StatusRow } from '@ui'
import { logs, manageNav } from '../../mocks/data'
import { desktop, dock, phone, side, status, type ScreenArgs } from './frame'

function Overview({ density }: ScreenArgs) {
  const stats = <StatStrip stats={[
    { label: 'tracks', value: '41,208', detail: '+112 this week' }, { label: 'listeners', value: '4', detail: '2 playing now' },
    { label: 'downloads', value: '3', detail: '1 failed', tone: 'bad' }, { label: 'disk', value: '1.2 TB', detail: '71% of 1.7 TB' },
  ]} />
  const body = (
    <>
      {stats}
      <Columns cols="1fr 1fr">
        <Pane label="connectors" action={{ label: 'manage' }}>
          <StatusRow tone="ok" title="Lidarr" detail="synced 2 min ago" />
          <StatusRow tone="ok" title="Pocket ID" detail="oidc · 4 users" />
          <StatusRow tone="bad" title="last.fm" detail="401 token expired · 3 scrobbles queued" detailTone="bad" action={<Button size="sm">Reconnect</Button>} />
          <StatusRow tone="ok" title="LRCLIB" detail="lyrics · 92% matched" />
        </Pane>
        <Pane label="downloads · 3" action={{ label: 'open' }} gap={14}>
          <Progress label="Tarn & Scree · Kaitiaki" value={62} showLabel showValue />
          <Progress label="Ana Kerei · Hui (deluxe)" value={18} showLabel showValue />
          <Progress label="Low Saddle · Night rivers" value={40} tone="bad" showLabel valueLabel="403 · retry in 4m" />
        </Pane>
      </Columns>
      <Pane label="recent activity" well action={{ label: 'all logs' }}><LogView entries={logs.slice(0, 8)} label="Recent activity" /></Pane>
    </>
  )
  return (
    <AppShell density={density}
      sidebar={side(manageNav(true), 'overview')}
      main={<Page label="Overview" header={<PageHeader title="Overview" description="whio 0.14 · up 12 days · last scan 4 min ago" actions={<><Button icon="refresh">Rescan</Button><Button variant="primary" icon="plus">Invite</Button></>} />}>{body}</Page>}
      status={status('scan idle · 3 jobs · 2 workers')}
      touch={{ tab: 'you', header: <MobileHeader back="back" title="Overview" actions={<IconButton icon="refresh" label="Rescan" />} />, body, dock }}
    />
  )
}

const meta = { title: 'Screens/Admin/Overview', component: Overview, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Overview>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
