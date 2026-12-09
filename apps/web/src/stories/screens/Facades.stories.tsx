import type { Meta } from '@storybook/react-vite'
import { AppShell, Badge, Button, IconButton, Menu, MenuItem, MenuSeparator, MobileHeader, Page, PageHeader, Pane, SecretReveal, StatusRow } from '@ui'
import { facades, manageNav } from '../../mocks/data'
import { desktop, dock, phone, side, status, type ScreenArgs } from './frame'

function Facades({ density }: ScreenArgs) {
  const header = <PageHeader title="Facade accounts" description="Passwords for Subsonic and Jellyfin apps. Each app gets its own, so you can revoke one without the rest." actions={<Button variant="primary" icon="plus">New account</Button>} />
  const more = (name: string) => (
    <Menu label={`${name} actions`} trigger={<IconButton icon="more" label="More" />}>
      <MenuItem id="rename" icon="edit">Rename</MenuItem>
      <MenuItem id="rotate" icon="refresh">Rotate password</MenuItem>
      <MenuSeparator />
      <MenuItem id="revoke" icon="trash" tone="danger">Revoke</MenuItem>
    </Menu>
  )
  const created = (
    <Pane label="kitchen speaker · created just now" tone="accent">
      <SecretReveal username="flynn-kitchen" secret="vO3t-Qe9m-xK2r-77pa" />
    </Pane>
  )
  const list = (
    <Pane label={`accounts · ${facades.length}`}>
      {facades.filter((f) => !f.fresh).map((f) => (
        <StatusRow key={f.id} tone={f.stale ? 'warn' : 'ok'} title={f.name}
          detail={<>last used {f.used}{f.ip !== '—' && ` · ${f.ip}`} {f.stale && <Badge tone="warn">stale</Badge>}</>}
          action={more(f.name)} />
      ))}
    </Pane>
  )
  return (
    <AppShell density={density}
      sidebar={side(manageNav(true), 'facades')}
      main={<Page label="Facade accounts" header={header}>{created}{list}</Page>}
      status={status('subsonic · jellyfin facades on :4533 · :8096')}
      touch={{ tab: 'you', header: <MobileHeader back="back" title="Facade accounts" actions={<IconButton icon="plus" label="New account" />} />, body: <>{created}{list}</>, dock }}
    />
  )
}

const meta = { title: 'Screens/Listener/Facade accounts', component: Facades, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Facades>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
