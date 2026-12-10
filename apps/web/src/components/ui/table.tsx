import {
  Cell as AriaCell, Column as AriaColumn, DropIndicator, Row as AriaRow, Table as AriaTable, TableBody as AriaTableBody,
  TableHeader as AriaTableHeader, composeRenderProps,
  type CellProps, type ColumnProps, type DropTarget, type RowProps, type TableBodyProps, type TableHeaderProps, type TableProps,
} from 'react-aria-components'
import { cn } from '@/lib/utils'

/**
 * a real table: keyboard nav, multi-select, row actions, drag to reorder.
 * widths go on columns with className (RAC's `width` only works when resizable).
 *
 * <Table aria-label="Tracks" onRowAction={play}>
 *   <TableHeader>
 *     <Column className="w-12">#</Column>
 *     <Column isRowHeader>title</Column>
 *     <Column className="w-16 text-right">time</Column>
 *   </TableHeader>
 *   <TableBody items={tracks}>
 *     {(t) => <Row data-current={...}><Cell>…</Cell>…</Row>}
 *   </TableBody>
 * </Table>
 */
export function Table({ className, ...props }: TableProps) {
  return <AriaTable data-slot="table" className={cn('w-full table-fixed border-collapse outline-none', className as string)} {...props} />
}

export function TableHeader<T extends object>({ className, ...props }: TableHeaderProps<T>) {
  return <AriaTableHeader data-slot="table-header" className={cn(className as string)} {...props} />
}

export function Column({ className, ...props }: ColumnProps) {
  return (
    <AriaColumn
      data-slot="column"
      className={cn('h-7 border-b border-line px-2 text-left font-mono text-cap font-normal text-fg3 outline-none', className as string)}
      {...props}
    />
  )
}

export function TableBody<T extends object>({ className, ...props }: TableBodyProps<T>) {
  return <AriaTableBody data-slot="table-body" className={cn(className as string)} {...props} />
}

/** `data-current` marks the playing row. disabled rows fade. */
export function Row<T extends object>({ className, ...props }: RowProps<T>) {
  return (
    <AriaRow
      data-slot="row"
      className={composeRenderProps(className, (c) => cn(
        'group/row text-fg1 outline-none',
        'hovered:*:bg-s1 focus-visible:*:shadow-[inset_0_1px_0_var(--brand),inset_0_-1px_0_var(--brand)]',
        'selected:*:bg-brand/14 selected:*:first:shadow-[inset_2px_0_0_var(--brand)]',
        'data-[current]:*:bg-acc/9 disabled:*:opacity-40 dragging:*:opacity-35',
        c,
      ))}
      {...props}
    />
  )
}

export function Cell({ className, ...props }: CellProps) {
  return (
    <AriaCell
      data-slot="cell"
      className={cn('h-row truncate border-b border-s2 px-2 outline-none', className as string)}
      {...props}
    />
  )
}

/** the 2px line that shows where dragged rows will land. pass it to useDragAndDrop's renderDropIndicator. */
export function TableDropIndicator({ target }: { target: DropTarget }) {
  return (
    <DropIndicator target={target} className="outline-none drop-target:*:bg-brand">
      <td colSpan={99} className="h-0.5 p-0" />
    </DropIndicator>
  )
}
