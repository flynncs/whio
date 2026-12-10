import { EmptyState, Page, PageHeader, Pane } from '@ui'

/** a route that exists in the nav but isn't built yet. says which step builds it. */
export function Placeholder({ title, step }: { title: string; step: string }) {
  return (
    <Page label={title} header={<PageHeader title={title} />}>
      <Pane>
        <EmptyState icon="sparkle" title="Not built yet" body={`This screen arrives with ${step}. Its design is in storybook already.`} />
      </Pane>
    </Page>
  )
}
