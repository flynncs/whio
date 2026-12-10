import type { Meta } from '@storybook/react-vite'
import { ChevronLeft, Ellipsis, Pencil, Plus, RefreshCw, Trash2 } from 'lucide-react'
import { Badge, StatusDot } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Item, ItemActions, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { Menu, MenuItem, MenuPopover, MenuSeparator, MenuTrigger } from '@/components/ui/menu'
import { Page, PageActions, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneAction, PaneContent, PaneLabel } from '@/components/ui/pane'
import { MobileBody, MobileDock, MobileHeader, MobileHeaderBack, MobileHeaderTitle, MobileShell, Shell } from '@/components/ui/shell'
import { SecretReveal } from '@features/accounts/SecretReveal'
import { facades, manageNav } from '../../mocks/data'
import { AppSidebar, AppStatus, AppTabBar, Dock, Screen, desktop, phone, type ScreenArgs } from '../frame'

function Body() {
  return (
    <>
      <Pane tone="accent">
        <PaneLabel>kitchen speaker · created just now</PaneLabel>
        <PaneAction>done</PaneAction>
        <PaneContent className="touch:px-4 touch:pb-4"><SecretReveal username="flynn-kitchen" password="vO3t-Qe9m-xK2r-77pa" /></PaneContent>
      </Pane>
      <Pane>
        <PaneLabel>accounts · {facades.length}</PaneLabel>
        <PaneContent>
          {facades.filter((f) => !f.fresh).map((f) => (
            <Item key={f.id} size="status">
              <StatusDot tone={f.stale ? 'warn' : 'ok'} />
              <ItemContent>
                <ItemTitle>{f.name}</ItemTitle>
                <ItemDescription>last used {f.used}{f.ip !== '—' && ` · ${f.ip}`} {f.stale && <Badge tone="warn">stale</Badge>}</ItemDescription>
              </ItemContent>
              <ItemActions>
                <MenuTrigger>
                  <Button size="icon" variant="ghost" aria-label={`Actions for ${f.name}`}><Ellipsis /></Button>
                  <MenuPopover>
                    <Menu aria-label={`${f.name} actions`}>
                      <MenuItem id="rename"><Pencil />Rename</MenuItem>
                      <MenuItem id="rotate"><RefreshCw />New password</MenuItem>
                      <MenuSeparator />
                      <MenuItem id="revoke" variant="danger"><Trash2 />Revoke</MenuItem>
                    </Menu>
                  </MenuPopover>
                </MenuTrigger>
              </ItemActions>
            </Item>
          ))}
        </PaneContent>
      </Pane>
    </>
  )
}

function Facades({ density }: ScreenArgs) {
  return (
    <Screen
      density={density}
      desktop={
        <Shell>
          <AppSidebar groups={manageNav(true)} current="facades" />
          <Page aria-label="Facade accounts">
            <PageHeader>
              <PageHeading>
                <PageTitle>Facade accounts</PageTitle>
                <PageDescription>Logins for Subsonic and Navidrome apps. Give each app its own, so you can revoke one without the rest.</PageDescription>
              </PageHeading>
              <PageActions><Button variant="primary"><Plus />New account</Button></PageActions>
            </PageHeader>
            <PageBody><Body /></PageBody>
          </Page>
          <AppStatus>subsonic at / · navidrome at /compat/navidrome</AppStatus>
        </Shell>
      }
      touch={
        <MobileShell>
          <MobileHeader>
            <MobileHeaderBack aria-label="Back"><ChevronLeft /></MobileHeaderBack>
            <MobileHeaderTitle>Facade accounts</MobileHeaderTitle>
            <Button size="icon" variant="ghost" aria-label="New account"><Plus /></Button>
          </MobileHeader>
          <MobileBody><Body /></MobileBody>
          <MobileDock><Dock /></MobileDock>
          <AppTabBar current="you" />
        </MobileShell>
      }
    />
  )
}

const meta = { title: 'Screens/Listener/Facade accounts', component: Facades, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof Facades>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
