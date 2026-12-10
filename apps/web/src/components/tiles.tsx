import { Play } from 'lucide-react'
import { Artwork } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Card, CardDescription, CardGrid, CardMedia, CardPlay, CardTitle } from '@/components/ui/card'
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Link } from '@/components/ui/link'
import type { RowView, TileView } from '@/lib/types'

// tiles and short lists of albums, artists, playlists and tracks, from view models.
// they compose Card and Item the same way on every screen.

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

