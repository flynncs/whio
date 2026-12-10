// pieces the listen screens share: tiles, short lists, load more, loading and error states.
import type { ReactNode } from 'react'
import { CircleAlert, Play } from 'lucide-react'
import { Artwork } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Card, CardDescription, CardGrid, CardMedia, CardPlay, CardTitle } from '@/components/ui/card'
import { Empty, EmptyDescription, EmptyIcon, EmptyTitle } from '@/components/ui/empty'
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Link } from '@/components/ui/link'
import type { RowView, TileView } from '@/lib/types'

export function Tiles({ items, layout, onPlay, className }: { items: TileView[]; layout?: 'row' | 'wrap'; onPlay?: (id: string) => void; className?: string }) {
  return (
    <CardGrid layout={layout} className={className}>
      {items.map((t) => (
        <Card key={t.id}>
          <CardMedia>
            <Link href={t.href} aria-label={t.title}><Artwork src={t.cover} size="fill" shape={t.round ? 'round' : 'square'} /></Link>
            {onPlay && <CardPlay aria-label={`Play ${t.title}`} onPress={() => onPlay(t.id)}><Play /></CardPlay>}
          </CardMedia>
          <CardTitle><Link href={t.href}>{t.title}</Link></CardTitle>
          {t.sub && <CardDescription>{t.sub}</CardDescription>}
        </Card>
      ))}
    </CardGrid>
  )
}

export function Rows({ items, onPlay }: { items: RowView[]; onPlay?: (id: string) => void }) {
  return (
    <>
      {items.map((r, i) => (
        <Item key={`${r.id}-${i}`}>
          <ItemMedia><Artwork src={r.cover} shape={r.round ? 'round' : 'square'} /></ItemMedia>
          <ItemContent>
            <ItemTitle>{r.href ? <Link href={r.href}>{r.title}</Link> : r.title}</ItemTitle>
            {r.sub && <ItemDescription>{r.sub}</ItemDescription>}
          </ItemContent>
          <ItemActions>
            {r.meta && <span className="font-mono text-num text-fg3">{r.meta}</span>}
            {onPlay && <Button size="icon-sm" variant="ghost" aria-label={`Play ${r.title}`} onPress={() => onPlay(r.id)}><Play className="fill-current" /></Button>}
          </ItemActions>
        </Item>
      ))}
    </>
  )
}

/** "load more" under a paged list, while there's more. */
export function LoadMore({ more, loading, onMore }: { more: boolean; loading?: boolean; onMore: () => void }) {
  if (!more) return null
  return (
    <div className="flex justify-center pt-4 touch:px-4">
      <Button isPending={loading} onPress={onMore}>Load more</Button>
    </div>
  )
}

export function Failed({ error }: { error: unknown }) {
  return (
    <Empty>
      <EmptyIcon><CircleAlert /></EmptyIcon>
      <EmptyTitle>Couldn't load this</EmptyTitle>
      <EmptyDescription>{error instanceof Error ? error.message : 'Something went wrong.'}</EmptyDescription>
    </Empty>
  )
}

export function Nothing({ icon, title, children }: { icon: ReactNode; title: string; children?: ReactNode }) {
  return (
    <Empty>
      <EmptyIcon>{icon}</EmptyIcon>
      <EmptyTitle>{title}</EmptyTitle>
      {children && <EmptyDescription>{children}</EmptyDescription>}
    </Empty>
  )
}
