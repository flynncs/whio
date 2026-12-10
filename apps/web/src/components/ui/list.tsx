import { DropIndicator, GridList, GridListItem, composeRenderProps, type DropTarget, type GridListItemProps, type GridListProps } from 'react-aria-components'
import { cn } from '@/lib/utils'
import { itemVariants } from './item'

/**
 * an interactive list of Item-shaped rows: keyboard nav, selection, actions, drag to reorder.
 * the touch form of a table, and pickers. for static rows use Item directly.
 *
 * <List aria-label="Tracks" items={tracks} onAction={play}>
 *   {(t) => (
 *     <ListItem textValue={t.title}>
 *       <ItemContent><ItemTitle>{t.title}</ItemTitle></ItemContent>
 *     </ListItem>
 *   )}
 * </List>
 */
export function List<T extends object>({ className, ...props }: GridListProps<T>) {
  return <GridList data-slot="list" className={cn('flex flex-col outline-none', className as string)} {...props} />
}

export function ListItem({ className, ...props }: GridListItemProps) {
  return (
    <GridListItem
      data-slot="list-item"
      className={composeRenderProps(className, (c) => cn(
        itemVariants(),
        'hovered:bg-s1 focus-visible:shadow-[inset_0_0_0_1px_var(--brand)] disabled:opacity-40 dragging:opacity-35',
        c,
      ))}
      {...props}
    />
  )
}

export function ListDropIndicator({ target }: { target: DropTarget }) {
  return <DropIndicator target={target} className="mx-4 h-0.5 outline-none drop-target:bg-brand" />
}
