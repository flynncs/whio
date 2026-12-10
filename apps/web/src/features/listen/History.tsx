import { Clock } from 'lucide-react'
import type { Track } from '@api/media'
import { Page, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import type { RowView } from '@/lib/types'
import { player } from '@/player'
import { useHistory } from './api'
import { trackRow } from './map'
import { Failed, LoadMore, Nothing, Rows } from './parts'

export interface HistoryDay { label: string; rows: RowView[] }

export interface HistoryViewProps {
  total?: number
  days: HistoryDay[]
  error?: unknown
  more?: boolean
  loading?: boolean
  onMore?: () => void
  onPlay?: (id: string) => void
}

export function HistoryView({ total, days, error, more = false, loading, onMore, onPlay }: HistoryViewProps) {
  return (
    <Page aria-label="History">
      <PageHeader>
        <PageHeading>
          <PageTitle>History</PageTitle>
          {total != null && <PageDescription>{total.toLocaleString()} plays</PageDescription>}
        </PageHeading>
      </PageHeader>
      <PageBody>
        {error ? <Failed error={error} /> : total === 0 && <Nothing icon={<Clock />} title="No listens yet">Tracks you play here or in an app show up as you listen.</Nothing>}
        {days.map((d) => (
          <Pane key={d.label}>
            <PaneLabel>{d.label}</PaneLabel>
            <PaneContent><Rows items={d.rows} onPlay={onPlay} /></PaneContent>
          </Pane>
        ))}
        {onMore && <LoadMore more={more} loading={loading} onMore={onMore} />}
      </PageBody>
    </Page>
  )
}

const dayLabel = (iso: string, now = new Date()) => {
  const d = new Date(iso)
  const days = Math.round((new Date(now.toDateString()).getTime() - new Date(d.toDateString()).getTime()) / 86_400_000)
  if (days === 0) return 'today'
  if (days === 1) return 'yesterday'
  return d.toLocaleDateString(undefined, { weekday: days < 7 ? 'long' : undefined, day: 'numeric', month: 'short', year: d.getFullYear() === now.getFullYear() ? undefined : 'numeric' }).toLowerCase()
}

const timeOf = (iso: string) => new Date(iso).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })

export function History() {
  const history = useHistory()
  const listens = history.data?.pages.flatMap((p) => p.items) ?? []
  const tracks = new Map<string, Track>()
  const days: HistoryDay[] = []
  for (const l of listens) {
    const label = dayLabel(l.listen_at)
    if (days.at(-1)?.label !== label) days.push({ label, rows: [] })
    if (l.track) tracks.set(l.track.id, l.track)
    days.at(-1)!.rows.push(l.track ? trackRow(l.track, timeOf(l.listen_at)) : { id: l.track_id, title: 'A track no longer in the library', meta: timeOf(l.listen_at) })
  }
  return (
    <HistoryView
      total={history.data?.pages[0]?.total}
      days={days}
      error={history.error}
      more={!!history.hasNextPage}
      loading={history.isFetchingNextPage}
      onMore={() => void history.fetchNextPage()}
      onPlay={(id) => { const t = tracks.get(id); if (t) player.play([t]) }}
    />
  )
}
