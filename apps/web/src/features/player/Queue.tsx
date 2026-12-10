import { useState } from 'react'
import type { ReactNode } from 'react'
import { ListMusic, Plus, Trash2, X } from 'lucide-react'
import { toTrackView } from '@api/media'
import { TrackTable } from '@/components/track-table'
import { Button } from '@/components/ui/button'
import { Empty, EmptyDescription, EmptyIcon, EmptyTitle } from '@/components/ui/empty'
import { Page, PageActions, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import { SelectionBar, SelectionCount, SelectionHint } from '@/components/ui/toolbar'
import type { TrackView } from '@/lib/types'
import { player, usePlayer } from '@/player'
import { AddToPlaylist } from '@/playlists'

export interface QueueViewProps {
  tracks: TrackView[]
  /** index of the playing track */
  current: number
  onPlay?: (index: number) => void
  onMove?: (from: number[], to: number, position: 'before' | 'after') => void
  onRemove?: (indexes: number[]) => void
  onClear?: () => void
  /** extra buttons for the selected rows, by queue index */
  selectionActions?: (indexes: number[]) => ReactNode
}

/** queue rows can repeat a track, so their keys are positions. */
const keyOf = (i: number) => `q${i}`
type Key = string | number
const indexOf = (key: Key) => Number(String(key).slice(1))

export function QueueView({ tracks, current, onPlay, onMove, onRemove, onClear, selectionActions }: QueueViewProps) {
  const rows = tracks.map((t, i) => ({ ...t, id: keyOf(i) }))
  const upcoming = rows.slice(current + 1)
  const [selected, setSelected] = useState<Set<Key>>(new Set())
  return (
    <Page aria-label="Queue">
      <PageHeader>
        <PageHeading>
          <PageTitle>Queue</PageTitle>
          {tracks.length > 0 && <PageDescription>{tracks.length} tracks · {upcoming.length} to go</PageDescription>}
        </PageHeading>
        {tracks.length > 0 && <PageActions><Button onPress={onClear}><Trash2 />Clear</Button></PageActions>}
      </PageHeader>
      <PageBody>
        {tracks.length === 0 ? (
          <Empty>
            <EmptyIcon><ListMusic /></EmptyIcon>
            <EmptyTitle>The queue is empty</EmptyTitle>
            <EmptyDescription>Play an album, an artist or a track and the rest lines up here.</EmptyDescription>
          </Empty>
        ) : (
          <Pane>
            <PaneLabel>playing and up next</PaneLabel>
            <PaneContent>
              {selected.size > 0 && (
                <SelectionBar aria-label={`${selected.size} selected`} className="mb-2">
                  <SelectionCount className="whitespace-nowrap">{selected.size} selected</SelectionCount>
                  {selectionActions?.([...selected].map(indexOf))}
                  <Button size="sm" variant="ghost" onPress={() => { onRemove?.([...selected].map(indexOf)); setSelected(new Set()) }}><Trash2 />Remove</Button>
                  <SelectionHint className="touch:hidden">drag rows to reorder</SelectionHint>
                  <Button size="icon-sm" aria-label="Clear selection" onPress={() => setSelected(new Set())}><X /></Button>
                </SelectionBar>
              )}
              <TrackTable
                tracks={rows}
                art
                columns={['album']}
                aria-label="Queue"
                playingId={keyOf(current)}
                onPlay={(k) => onPlay?.(indexOf(k))}
                selectionMode={onRemove ? 'multiple' : 'none'}
                selectedKeys={selected}
                onSelectionChange={(keys) => setSelected(keys === 'all' ? new Set(rows.map((r) => r.id)) : new Set(keys))}
                onReorder={onMove && ((keys, target, position) => onMove([...keys].map(indexOf), indexOf(target), position))}
              />
            </PaneContent>
          </Pane>
        )}
      </PageBody>
    </Page>
  )
}

export function Queue() {
  const queue = usePlayer((s) => s.queue)
  const index = usePlayer((s) => s.index)
  return (
    <QueueView
      tracks={queue.map(toTrackView)}
      current={index}
      onPlay={player.playAt}
      onMove={player.moveInQueue}
      onRemove={player.removeFromQueue}
      onClear={player.clearQueue}
      selectionActions={(indexes) => (
        <AddToPlaylist trackIds={indexes.map((i) => queue[i].id)}><Button size="sm" variant="ghost"><Plus />Add to…</Button></AddToPlaylist>
      )}
    />
  )
}
