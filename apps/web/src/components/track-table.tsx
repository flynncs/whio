import type { Key, Selection } from 'react-aria-components'
import { useDragAndDrop } from 'react-aria-components'
import { Ellipsis, GripVertical, Heart, Play } from 'lucide-react'
import type { JSX } from 'react'
import { useDensity } from '@/lib/density'
import type { TrackView } from '@/lib/types'
import { cn } from '@/lib/utils'
import { Artwork } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { List, ListDropIndicator, ListItem } from '@/components/ui/list'
import { Cell, Column, Row, Table, TableBody, TableDropIndicator, TableHeader } from '@/components/ui/table'

// the track list block, built from Table on desktop and List on touch.
// it takes data because every track list in the app is the same shape; the parts
// underneath (Table, Row, Cell, List, ListItem) are there for anything different.

export type TrackColumn = 'plays' | 'album' | 'heart' | 'source'

export interface TrackTableProps {
  tracks: TrackView[]
  'aria-label': string
  /** optional columns; title and time always show */
  columns?: TrackColumn[]
  /** cover art instead of the track number (playlists, search) */
  art?: boolean
  playingId?: Key
  selectionMode?: 'none' | 'multiple'
  selectedKeys?: Selection
  onSelectionChange?: (keys: Selection) => void
  /** double click or enter */
  onPlay?: (id: Key) => void
  /** the row's … button */
  onMore?: (id: Key) => void
  /** enables drag to reorder */
  onReorder?: (keys: Set<Key>, target: Key, position: 'before' | 'after') => void
}

export function TrackTable(props: TrackTableProps) {
  return useDensity() === 'touch' ? <TrackList {...props} /> : <TrackGrid {...props} />
}

function useReorder(tracks: TrackView[], onReorder: TrackTableProps['onReorder'], indicator: (t: Parameters<typeof TableDropIndicator>[0]['target']) => JSX.Element) {
  const { dragAndDropHooks } = useDragAndDrop({
    getItems: (keys) => [...keys].map((k) => ({ 'text/plain': tracks.find((t) => t.id === k)?.title ?? String(k) })),
    onReorder: (e) => onReorder?.(e.keys as Set<Key>, e.target.key, e.target.dropPosition === 'before' ? 'before' : 'after'),
    renderDropIndicator: (target) => indicator(target),
  })
  return onReorder ? dragAndDropHooks : undefined
}

const pad = (i: number) => String(i + 1).padStart(2, '0')

function DragHandle({ title }: { title: string }) {
  return <Button slot="drag" variant="ghost" size="icon-sm" className="text-fg3" aria-label={`Drag ${title}`}><GripVertical /></Button>
}

function MoreButton({ title, onPress }: { title: string; onPress: () => void }) {
  return <Button variant="ghost" size="icon-sm" aria-label={`More for ${title}`} onPress={onPress}><Ellipsis /></Button>
}

function TrackGrid({ tracks, columns = ['plays', 'heart'], art, playingId, selectionMode = 'none', selectedKeys, onSelectionChange, onPlay, onMore, onReorder, ...rest }: TrackTableProps) {
  const dnd = useReorder(tracks, onReorder, (target) => <TableDropIndicator target={target} />)
  const max = Math.max(1, ...tracks.map((t) => t.plays ?? 0))
  const has = (c: TrackColumn) => columns.includes(c)
  const selecting = selectionMode === 'multiple'
  return (
    <Table
      aria-label={rest['aria-label']}
      selectionMode={selectionMode}
      selectionBehavior={selecting ? 'toggle' : undefined}
      selectedKeys={selectedKeys}
      onSelectionChange={onSelectionChange}
      onRowAction={onPlay}
      disabledKeys={tracks.filter((t) => t.unavailable).map((t) => t.id)}
      dragAndDropHooks={dnd}
    >
      <TableHeader>
        {dnd && <Column className="w-8" aria-label="Reorder" />}
        {selecting && <Column className="w-9" aria-label="Select" />}
        <Column className={art ? 'w-14' : 'w-12'}>{art ? '' : '#'}</Column>
        <Column isRowHeader>title</Column>
        {has('album') && <Column>album</Column>}
        {has('source') && <Column className="w-24">source</Column>}
        {has('plays') && <Column className="w-32 text-right">plays</Column>}
        {has('heart') && <Column className="w-9" aria-label="Loved" />}
        <Column className="w-16 text-right">time</Column>
        {onMore && <Column className="w-11" aria-label="Actions" />}
      </TableHeader>
      <TableBody items={tracks}>
        {(t) => {
          const i = tracks.indexOf(t)
          return (
            <Row id={t.id} textValue={t.title} data-current={t.id === playingId || undefined} className={cn(art && '*:h-11')}>
              {dnd && <Cell><DragHandle title={t.title} /></Cell>}
              {selecting && <Cell><Checkbox slot="selection" aria-label={`Select ${t.title}`} /></Cell>}
              <Cell>
                {art ? <Artwork src={t.cover} size={32} /> : (
                  <span className="grid w-9 justify-items-center font-mono text-num text-fg3 group-data-[current]/row:text-acc">
                    <span className="group-hover/row:hidden group-data-[current]/row:hidden">{pad(i)}</span>
                    <Play className="hidden size-3 fill-current text-fg0 group-hover/row:block group-data-[current]/row:block group-data-[current]/row:text-acc" />
                  </span>
                )}
              </Cell>
              <Cell>
                {art ? (
                  <span className="flex flex-col leading-4.5">
                    <span className="truncate text-fg group-data-[current]/row:text-acc">{t.title}</span>
                    <span className="truncate font-mono text-cap text-fg3">{t.unavailable ?? t.artist}</span>
                  </span>
                ) : (
                  <>
                    <span className="text-fg group-data-[current]/row:text-acc">{t.title}</span>
                    {(t.featuring || t.unavailable) && <span className="text-small text-fg3"> {t.unavailable ?? `with ${t.featuring}`}</span>}
                  </>
                )}
              </Cell>
              {has('album') && <Cell className="text-small text-fg2">{t.album}</Cell>}
              {has('source') && <Cell className="font-mono text-cap text-fg3">{t.source === 'online' ? 'online' : 'on disk'}</Cell>}
              {has('plays') && (
                <Cell>
                  <span className="flex items-center justify-end gap-2">
                    <span className="relative h-0.5 w-16 bg-line">
                      <span className="absolute inset-y-0 left-0 bg-fg3 group-data-[current]/row:bg-acc" style={{ width: `${((t.plays ?? 0) / max) * 100}%` }} />
                    </span>
                    <span className="w-7 text-right font-mono text-num text-fg3">{t.plays ?? '—'}</span>
                  </span>
                </Cell>
              )}
              {has('heart') && (
                <Cell>
                  <Heart aria-label={t.loved ? 'Loved' : undefined} className={cn('mx-auto size-3', t.loved ? 'fill-love text-love' : 'text-fg2 opacity-0 group-hover/row:opacity-100')} />
                </Cell>
              )}
              <Cell className="text-right font-mono text-num text-fg3 group-data-[current]/row:text-acc">{t.duration}</Cell>
              {onMore && (
                <Cell>
                  <span className="opacity-0 group-hover/row:opacity-100 group-focus-within/row:opacity-100">
                    <MoreButton title={t.title} onPress={() => onMore(t.id)} />
                  </span>
                </Cell>
              )}
            </Row>
          )
        }}
      </TableBody>
    </Table>
  )
}

function TrackList({ tracks, art, playingId, selectionMode = 'none', selectedKeys, onSelectionChange, onPlay, onMore, onReorder, ...rest }: TrackTableProps) {
  const dnd = useReorder(tracks, onReorder, (target) => <ListDropIndicator target={target} />)
  const selecting = selectionMode === 'multiple'
  return (
    <List
      aria-label={rest['aria-label']}
      items={tracks}
      selectionMode={selectionMode}
      selectionBehavior={selecting ? 'toggle' : undefined}
      selectedKeys={selectedKeys}
      onSelectionChange={onSelectionChange}
      onAction={onPlay}
      disabledKeys={tracks.filter((t) => t.unavailable).map((t) => t.id)}
      dragAndDropHooks={dnd}
    >
      {(t) => {
        const i = tracks.indexOf(t)
        const current = t.id === playingId
        const sub = t.unavailable ?? (art ? t.artist : t.featuring && `with ${t.featuring}`)
        return (
          <ListItem id={t.id} textValue={t.title} data-current={current || undefined}>
            {selecting && <Checkbox slot="selection" aria-label={`Select ${t.title}`} />}
            {art ? <Artwork src={t.cover} size={40} /> : (
              <span className="w-5 font-mono text-num text-fg3">{current ? <Play className="size-2.5 fill-acc text-acc" /> : pad(i)}</span>
            )}
            <ItemContent>
              <ItemTitle>{t.title}</ItemTitle>
              {sub && <ItemDescription>{sub}</ItemDescription>}
            </ItemContent>
            <span className="flex flex-none items-center gap-2">
              {t.loved && <Heart aria-label="Loved" className="size-3 fill-love text-love" />}
              <span className="font-mono text-num text-fg3">{t.duration}</span>
              {dnd ? <DragHandle title={t.title} /> : onMore && <MoreButton title={t.title} onPress={() => onMore(t.id)} />}
            </span>
          </ListItem>
        )
      }}
    </List>
  )
}

