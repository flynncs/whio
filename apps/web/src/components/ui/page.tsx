import type { ComponentProps } from 'react'
import { cn } from '@/lib/utils'

/**
 * the main column of a desktop screen. the header stays put and the body scrolls.
 * on touch it dissolves into the shell's scrolling body.
 *
 * <Page aria-label="Accounts">
 *   <PageHeader>
 *     <PageHeading>
 *       <PageTitle>Accounts</PageTitle>
 *       <PageDescription>…</PageDescription>
 *     </PageHeading>
 *     <PageActions><Button variant="primary">Add</Button></PageActions>
 *   </PageHeader>
 *   <PageBody>…panes…</PageBody>
 * </Page>
 */
export function Page({ className, ...props }: ComponentProps<'main'>) {
  return <main data-slot="page" className={cn('flex min-h-0 min-w-0 flex-col gap-6 touch:contents', className)} {...props} />
}

/** title, one line of context, actions on the right with the primary last. on touch the title moves to the mobile header. */
export function PageHeader({ className, ...props }: ComponentProps<'header'>) {
  return <header data-slot="page-header" className={cn('flex flex-none items-start gap-2 touch:flex-col touch:px-4', className)} {...props} />
}

export function PageHeading({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="page-heading" className={cn('min-w-0 flex-1', className)} {...props} />
}

export function PageTitle({ className, ...props }: ComponentProps<'h1'>) {
  return <h1 data-slot="page-title" className={cn('text-h2 text-fg0 touch:sr-only', className)} {...props} />
}

export function PageDescription({ className, ...props }: ComponentProps<'p'>) {
  return <p data-slot="page-description" className={cn('mt-1.5 max-w-150 text-small text-fg2', className)} {...props} />
}

/** md buttons. they go full width on touch. */
export function PageActions({ className, ...props }: ComponentProps<'div'>) {
  return (
    <div
      data-slot="page-actions"
      className={cn('flex flex-wrap items-center justify-end gap-2 touch:w-full touch:*:flex-1', className)}
      {...props}
    />
  )
}

/** the scrolling part. children keep their height; give one `flex-1` to fill. */
export function PageBody({ className, ...props }: ComponentProps<'div'>) {
  return (
    <div
      data-slot="page-body"
      className={cn('-m-0.5 -mt-2.5 flex min-h-0 flex-1 flex-col gap-7 overflow-auto p-0.5 pt-2.5 *:flex-none touch:contents', className)}
      {...props}
    />
  )
}

/** side-by-side panes. set the columns with a grid-cols class, e.g. `grid-cols-[2fr_1fr]`. one column on touch. */
export function Columns({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="columns" className={cn('grid grid-cols-2 items-start gap-6 touch:flex touch:flex-col touch:items-stretch touch:gap-5.5', className)} {...props} />
}

/** a column of form fields at a readable width. */
export function FormStack({ className, ...props }: ComponentProps<'div'>) {
  return <div data-slot="form-stack" className={cn('flex max-w-140 flex-col gap-5', className)} {...props} />
}
