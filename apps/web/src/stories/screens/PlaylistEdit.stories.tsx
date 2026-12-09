import { useState } from 'react'
import type { Meta } from '@storybook/react-vite'
import type { Selection } from 'react-aria-components'
import { ActionBar, AppShell, Button, Hero, IconButton, MediaRow, MobileHeader, Mosaic, Page, Pane, SearchField, SelectionBar, TrackTable, type BulkAction } from '@ui'
import { cover, lateDrives, listenNav } from '../../mocks/data'
import { desktop, dock, phone, side, status, type ScreenArgs } from './frame'

function PlaylistEdit({ density }: ScreenArgs) {
  const [sel, setSel] = useState<Selection>(new Set(['p2', 'p4']))
  const count = sel === 'all' ? lateDrives.length : sel.size
  const bulk: BulkAction[] = [{ id: 'next', label: 'Play next', icon: 'queue' }, { id: 'add', label: 'Add to…', icon: 'plus' }, { id: 'rm', label: 'Remove', icon: 'trash', tone: 'danger' }]
  const hero = (
    <Hero art={<Mosaic srcs={[cover(3), cover(2), cover(7), cover(5)]} size={200} />} eyebrow="playlist · yours · editing" title="Late drives" facts={[['tracks', '64'], ['length', '4 h 12 min'], ['updated', 'today']]}
      actions={<><Button variant="primary" icon="play">Play</Button><Button icon="edit">Rename</Button><IconButton icon="more" label="More" variant="default" /></>} />
  )
  const table = <TrackTable tracks={lateDrives} label="Late drives" columns={['album', 'heart']} art selectionMode="multiple" selectedKeys={sel} onSelectionChange={setSel} onReorder={() => {}} />
  const suggestions = (
    <Pane as="aside" label="add tracks" gap={8}>
      <SearchField aria-label="Search to add" placeholder="Search to add" />
      <span className="w-cap" style={{ marginTop: 8 }}>suggested · from what's here</span>
      {['Kōwhai', 'Saddle', 'Low tide', 'Paddock', 'Harbour'].map((t, i) => (
        <MediaRow key={t} cover={cover(((i + 2) % 8) + 1)} artSize={32} title={t} subtitle="Ana Kerei" trailing={<IconButton icon="plus" label={`Add ${t}`} size="sm" />} />
      ))}
    </Pane>
  )
  return (
    <AppShell density={density} asideWidth={320}
      sidebar={side(listenNav('late'), 'late')}
      main={
        <Page label="Late drives" header={hero}>
          <Pane label="tracks · drag to reorder" tone="accent">
            {count > 0 && <SelectionBar count={count} actions={bulk} onClear={() => setSel(new Set())} />}
            {table}
          </Pane>
        </Page>
      }
      aside={suggestions}
      status={status(`${count} selected · esc to clear`)}
      touch={{
        tab: 'library',
        header: <MobileHeader back="close" title={`${count} selected`} actions={<Button size="sm" variant="primary">Done</Button>} />,
        body: <>{table}</>,
        footer: count > 0 ? <ActionBar actions={bulk} /> : undefined, dock,
        chrome: count === 0,
      }}
    />
  )
}

const meta = { title: 'Screens/Listener/Playlist edit', component: PlaylistEdit, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof PlaylistEdit>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
