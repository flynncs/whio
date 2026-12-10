import { Sparkles } from 'lucide-react'
import { Empty, EmptyDescription, EmptyIcon, EmptyTitle } from '@/components/ui/empty'
import { Page, PageBody, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneContent } from '@/components/ui/pane'

/** a route that exists in the nav but isn't built yet. says which step builds it. */
export function Placeholder({ title, step }: { title: string; step: string }) {
  return (
    <Page aria-label={title}>
      <PageHeader><PageHeading><PageTitle>{title}</PageTitle></PageHeading></PageHeader>
      <PageBody>
        <Pane>
          <PaneContent>
            <Empty>
              <EmptyIcon><Sparkles /></EmptyIcon>
              <EmptyTitle>Not built yet</EmptyTitle>
              <EmptyDescription>This screen arrives with {step}. Its design is in storybook already.</EmptyDescription>
            </Empty>
          </PaneContent>
        </Pane>
      </PageBody>
    </Page>
  )
}
