import { Page, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import { Item, ItemContent, ItemTitle } from '@/components/ui/item'
import { Link } from '@/components/ui/link'
import { navFor } from './nav'
import { useMe } from './session'

/** the "you" tab on touch: account and admin links. on desktop these live in the sidebar. */
export function YouMenu() {
  const me = useMe()
  const groups = navFor(me).filter((g) => g.label !== 'listen')
  return (
    <Page aria-label="You">
      <PageHeader>
        <PageHeading>
          <PageTitle>{me.display_name || me.username}</PageTitle>
          {me.role === 'admin' && <PageDescription>admin</PageDescription>}
        </PageHeading>
      </PageHeader>
      <PageBody>
        {groups.map((g) => (
          <Pane key={g.label}>
            <PaneLabel>{g.label}</PaneLabel>
            <PaneContent>
              {g.links.map((l) => (
                <Item key={l.href} className="p-0 touch:p-0">
                  <Link href={l.href} className="flex flex-1 items-center gap-3 self-stretch px-1 touch:px-4 [&>svg]:size-4 [&>svg]:text-fg2">
                    <l.icon />
                    <ItemContent><ItemTitle>{l.label}</ItemTitle></ItemContent>
                  </Link>
                </Item>
              ))}
            </PaneContent>
          </Pane>
        ))}
      </PageBody>
    </Page>
  )
}
