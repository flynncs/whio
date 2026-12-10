import { NavItem, Page, PageHeader, Pane } from '@ui'
import { navFor } from './nav'
import { useMe } from './session'

/** the "you" tab on touch: account and admin links. on desktop these live in the sidebar. */
export function YouMenu() {
  const me = useMe()
  const groups = navFor(me).filter((g) => g.label !== 'listen')
  return (
    <Page label="You" header={<PageHeader title={me.display_name || me.username} description={me.role === 'admin' ? 'admin' : undefined} />}>
      {groups.map((g) => (
        <Pane key={g.label} label={g.label}>
          {g.links.map((l) => <NavItem key={l.id} link={l} />)}
        </Pane>
      ))}
    </Page>
  )
}
