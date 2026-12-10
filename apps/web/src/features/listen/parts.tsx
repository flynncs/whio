// pieces the listen screens share: tiles, short lists, load more, loading and error states.
import type { ReactNode } from 'react'
import { CircleAlert } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Empty, EmptyDescription, EmptyIcon, EmptyTitle } from '@/components/ui/empty'
export { Rows, Tiles } from '@/components/tiles'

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
