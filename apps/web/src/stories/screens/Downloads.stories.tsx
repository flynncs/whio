import { useState } from 'react'
import type { Meta } from '@storybook/react-vite'
import { ActionBar, AppShell, Button, ChipGroup, Facts, IconButton, LogView, MobileHeader, Page, PageHeader, Pane, SelectionBar, StatusRow, type BulkAction } from '@ui'
import { logs, manageNav } from '../../mocks/data'
import { desktop, dock, phone, side, status, type ScreenArgs } from './frame'

const jobs = [
  { id: 'j1', title: 'Tarn & Scree · Kaitiaki', detail: 'lidarr · 6 of 10 tracks · 4.1 MB/s', value: 62, tone: 'accent' as const },
  { id: 'j2', title: 'Ana Kerei · Hui (deluxe)', detail: 'search · 2 of 14 · 1.2 MB/s', value: 18, tone: 'accent' as const },
  { id: 'j3', title: 'Low Saddle · Night rivers', detail: '403 from source · retry 2/5 in 4m', value: 40, tone: 'bad' as const },
]

function Downloads({ density }: ScreenArgs) {
  const [selected, setSelected] = useState(new Set(['j3']))
  const bulk: BulkAction[] = [{ id: 'retry', label: 'Retry', icon: 'refresh' }, { id: 'cancel', label: 'Cancel', icon: 'x', tone: 'danger' }]
  const list = (
    <Pane label="queue" tabs={[{ id: 'active', label: 'active · 3' }, { id: 'done', label: 'done · 128' }, { id: 'failed', label: 'failed · 1' }]} selectedTab="active" >
      {selected.size > 0 && density === 'desktop' && <SelectionBar count={selected.size} actions={bulk} onClear={() => setSelected(new Set())} />}
      {jobs.map((j) => (
        <StatusRow key={j.id} tone={j.tone === 'bad' ? 'bad' : 'accent'} title={j.title} detail={j.detail} detailTone={j.tone === 'bad' ? 'bad' : undefined}
          selected={selected.has(j.id)} progress={{ value: j.value, tone: j.tone }} action={<IconButton icon="more" label="More" />} />
      ))}
    </Pane>
  )
  const detail = (
    <Pane as="aside" label="night rivers · failed" tone="bad" gap={16}>
      <Facts items={[['source', 'search · bandcamp'], ['requested', 'ana · 22:24'], ['attempts', '2 of 5'], ['next', 'in 4 min'], ['target', '/music/Low Saddle/Night rivers']]} />
      <div style={{ display: 'flex', gap: 8 }}><Button icon="refresh">Retry now</Button><Button variant="ghost" tone="danger" icon="x">Cancel</Button></div>
      <LogView entries={logs.filter((l) => l.source === 'download' || l.source === 'jobs')} showSource={false} label="Job log" />
    </Pane>
  )
  const filters = <ChipGroup aria-label="Source" scroll items={[{ id: 'all', label: 'All' }, { id: 'lidarr', label: 'Lidarr', count: 1 }, { id: 'search', label: 'Search', count: 2 }]} defaultSelectedKeys={['all']} />
  return (
    <AppShell density={density} asideWidth={380}
      sidebar={side(manageNav(true), 'downloads')}
      main={<Page label="Downloads" header={<PageHeader title="Downloads" description="3 running · 1 failed · 2 workers" actions={<><Button icon="sliders">Settings</Button><Button variant="primary" icon="plus">Request</Button></>} />}>{filters}{list}</Page>}
      aside={detail}
      status={status('2 workers · 5.3 MB/s')}
      touch={{
        tab: 'you',
        header: <MobileHeader back="back" title="Downloads" actions={<IconButton icon="plus" label="Request" />} />,
        body: <>{filters}{list}</>,
        footer: selected.size > 0 ? <ActionBar actions={bulk} /> : undefined, dock, chrome: selected.size === 0,
      }}
    />
  )
}

const meta = { title: 'Screens/Admin/Downloads', component: Downloads, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Downloads>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
