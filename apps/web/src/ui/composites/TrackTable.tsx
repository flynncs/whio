import type { Key, Selection } from 'react-aria-components'
import {
  Button as AriaButton, Cell, Column, DropIndicator, GridList, GridListItem, Row, Table, TableBody, TableHeader, useDragAndDrop,
} from 'react-aria-components'
import { useDensity } from '../density'
import { Icon } from '../icon'
import { Artwork } from '../primitives/Artwork'
import { Checkbox } from '../primitives/Toggles'
import { IconButton } from '../primitives/Button'
import type { TrackView } from '../types'
import './track-table.css'
import './rows.css'
import '../primitives/button.css'

export type TrackColumn = 'plays' | 'album' | 'heart' | 'source'

export interface TrackTableProps {
  tracks: TrackView[]
  label: string
  /** which optional columns to show; title and time always show */
  columns?: TrackColumn[]
  /** show cover art in the title cell (playlists, search) instead of a track number */
  art?: boolean
  playingId?: string
  selectionMode?: 'none' | 'multiple'
  selectedKeys?: Selection
  onSelectionChange?: (keys: Selection) => void
  /** play a row (double click / enter) */
  onPlay?: (id: Key) => void
  /** open the row's menu */
  onMore?: (id: Key) => void
  /** enables drag to reorder */
  onReorder?: (keys: Set<Key>, target: Key, position: 'before' | 'after') => void
}

/** the track list. desktop: a real table with hover actions, multi-select and drag to reorder.
 *  touch: MediaRows, with the extra columns folded into the second line. */
export function TrackTable(props: TrackTableProps) {
  return useDensity() === 'touch' ? <TrackList {...props} /> : <TrackGrid {...props} />
}

function useReorder(tracks: TrackView[], onReorder: TrackTableProps['onReorder'], indicatorClass: string, asRow: boolean) {
  const { dragAndDropHooks } = useDragAndDrop({
    getItems: (keys) => [...keys].map((k) => ({ 'text/plain': tracks.find((t) => t.id === k)?.title ?? String(k) })),
    onReorder: (e) => onReorder?.(e.keys as Set<Key>, e.target.key, e.target.dropPosition === 'before' ? 'before' : 'after'),
    renderDropIndicator: (target) =>
      asRow ? <DropIndicator target={target} className={indicatorClass}><td colSpan={99} /></DropIndicator> : <DropIndicator target={target} className={indicatorClass} />,
  })
  return onReorder ? dragAndDropHooks : undefined
}

function TrackGrid({ tracks, label, columns = ['plays', 'heart'], art, playingId, selectionMode = 'none', selectedKeys, onSelectionChange, onPlay, onMore, onReorder }: TrackTableProps) {
  const dnd = useReorder(tracks, onReorder, 'w-tt-drop', true)
  const max = Math.max(1, ...tracks.map((t) => t.plays ?? 0))
  const has = (c: TrackColumn) => columns.includes(c)
  const selecting = selectionMode === 'multiple'
  return (
    <Table
      aria-label={label}
      className="w-tt"
      data-art={art || undefined}
      selectionMode={selectionMode}
      selectionBehavior={selecting ? 'toggle' : undefined}
      selectedKeys={selectedKeys}
      onSelectionChange={onSelectionChange}
      onRowAction={onPlay}
      disabledKeys={tracks.filter((t) => t.unavailable).map((t) => t.id)}
      dragAndDropHooks={dnd}
    >
      <TableHeader>
        {dnd && <Column style={{ width: 32 }} aria-label="Reorder" />}
        {selecting && <Column style={{ width: 36 }} aria-label="Select" />}
        <Column style={{ width: art ? 56 : 48 }}>{art ? '' : '#'}</Column>
        <Column isRowHeader>title</Column>
        {has('album') && <Column>album</Column>}
        {has('source') && <Column style={{ width: 96 }}>source</Column>}
        {has('plays') && <Column style={{ width: 128 }}><span style={{ display: 'block', textAlign: 'right' }}>plays</span></Column>}
        {has('heart') && <Column style={{ width: 36 }} aria-label="Loved" />}
        <Column style={{ width: 64 }}><span style={{ display: 'block', textAlign: 'right' }}>time</span></Column>
        {onMore && <Column style={{ width: 44 }} aria-label="Actions" />}
      </TableHeader>
      <TableBody items={tracks}>
        {(t) => {
          const i = tracks.indexOf(t)
          const current = t.id === playingId
          return (
            <Row id={t.id} textValue={t.title} data-current={current || undefined} data-unavailable={t.unavailable ? true : undefined}>
              {dnd && <Cell><AriaButton slot="drag" className="drag w-btn" data-variant="ghost" data-size="sm" data-icon-only aria-label="Drag to reorder"><Icon name="drag" size={14} /></AriaButton></Cell>}
              {selecting && <Cell><Checkbox slot="selection" aria-label={`Select ${t.title}`} /></Cell>}
              <Cell>
                {art ? <Artwork src={t.cover} size={32} /> : (
                  <span className="lead">
                    <span className="n w-num">{String(i + 1).padStart(2, '0')}</span>
                    <span className="play"><Icon name="play" size={12} /></span>
                  </span>
                )}
              </Cell>
              <Cell>
                {art ? (
                  <span className="cell2"><span className="t w-ell">{t.title}</span><span className="w-cap w-ell">{t.unavailable ?? t.artist}</span></span>
                ) : (
                  <><span className="t">{t.title}</span>{t.featuring && <span className="feat"> with {t.featuring}</span>}{t.unavailable && <span className="feat"> {t.unavailable}</span>}</>
                )}
              </Cell>
              {has('album') && <Cell><span className="w-small" style={{ color: 'var(--fg2)' }}>{t.album}</span></Cell>}
              {has('source') && <Cell><span className="w-cap">{t.source === 'online' ? 'online' : 'on disk'}</span></Cell>}
              {has('plays') && (
                <Cell>
                  <span className="plays">
                    <span className="bar"><i style={{ width: `${((t.plays ?? 0) / max) * 100}%` }} /></span>
                    <span className="w-num" style={{ width: 28, textAlign: 'right' }}>{t.plays ?? '—'}</span>
                  </span>
                </Cell>
              )}
              {has('heart') && <Cell><span className="heart">{t.loved ? <Icon name="heart" size={12} /> : <span className="off"><Icon name="heartOutline" size={12} /></span>}</span></Cell>}
              <Cell><span className="w-num" style={{ display: 'block', textAlign: 'right' }}>{t.duration}</span></Cell>
              {onMore && <Cell><span className="acts"><IconButton icon="more" label={`More for ${t.title}`} size="sm" onPress={() => onMore(t.id)} /></span></Cell>}
            </Row>
          )
        }}
      </TableBody>
    </Table>
  )
}

function TrackList({ tracks, label, art, playingId, selectionMode = 'none', selectedKeys, onSelectionChange, onPlay, onMore, onReorder }: TrackTableProps) {
  const dnd = useReorder(tracks, onReorder, 'w-tl-drop', false)
  const selecting = selectionMode === 'multiple'
  return (
    <GridList
      aria-label={label}
      className="w-tl"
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
        return (
          <GridListItem id={t.id} textValue={t.title} className="w-mrow" data-current={current || undefined} style={t.unavailable ? { opacity: 0.4 } : undefined}>
            {selecting && <Checkbox slot="selection" aria-label={`Select ${t.title}`} />}
            {art ? <img className="w-art" src={t.cover} alt="" width={40} height={40} /> : (
              <span style={{ width: 20 }}>{current ? <Icon name="play" size={10} style={{ color: 'var(--acc)' }} /> : <span className="w-num">{String(i + 1).padStart(2, '0')}</span>}</span>
            )}
            <span className="txt">
              <span className="t w-ell">{t.title}</span>
              {(art || t.featuring || t.unavailable) && <span className="w-cap w-ell">{t.unavailable ?? (art ? t.artist : `with ${t.featuring}`)}</span>}
            </span>
            <span className="trail">
              {t.loved && <span className="heart"><Icon name="heart" size={12} /></span>}
              <span className="w-num">{t.duration}</span>
              {dnd ? <AriaButton slot="drag" className="w-btn" data-variant="ghost" data-size="sm" data-icon-only aria-label="Drag to reorder"><Icon name="drag" /></AriaButton> : onMore && <IconButton icon="more" label={`More for ${t.title}`} size="sm" onPress={() => onMore(t.id)} />}
            </span>
          </GridListItem>
        )
      }}
    </GridList>
  )
}
