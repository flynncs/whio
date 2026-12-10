import { useState } from 'react'
import type { Meta } from '@storybook/react-vite'
import type { Selection } from 'react-aria-components'
import { Ellipsis, ListPlus, Pencil, Play, Plus, Trash2, X } from 'lucide-react'
import { TrackTable } from '@/components/track-table'
import { Artwork, Mosaic } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Fact, FactLabel, FactValue, Facts } from '@/components/ui/facts'
import { Input } from '@/components/ui/field'
import { Hero, HeroActions, HeroArt, HeroContent, HeroEyebrow, HeroTitle } from '@/components/ui/hero'
import { Item, ItemActions, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { Page, PageBody } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import { SearchField } from '@/components/ui/search-field'
import { MobileBody, MobileDock, MobileHeader, MobileHeaderBack, MobileHeaderTitle, MobileShell, Shell, ShellAside } from '@/components/ui/shell'
import { ActionBar, ActionBarButton, SelectionBar, SelectionCount, SelectionHint } from '@/components/ui/toolbar'
import { cover, lateDrives, listenNav } from '../../mocks/data'
import { AppSidebar, AppStatus, AppTabBar, Dock, Screen, desktop, phone, type ScreenArgs } from '../frame'

function PlaylistEdit({ density }: ScreenArgs) {
  const [sel, setSel] = useState<Selection>(new Set(['p2', 'p4']))
  const count = sel === 'all' ? lateDrives.length : sel.size
  const table = (
    <TrackTable tracks={lateDrives} aria-label="Late drives" columns={['album', 'heart']} art
      selectionMode="multiple" selectedKeys={sel} onSelectionChange={setSel} onReorder={() => {}} />
  )
  return (
    <Screen
      density={density}
      desktop={
        <Shell className="[--spacing-aside:320px]">
          <AppSidebar groups={listenNav()} current="late" />
          <Page aria-label="Late drives">
            <Hero className="px-0 pt-5 pb-0">
              <HeroArt><Mosaic srcs={[cover(3), cover(2), cover(7), cover(5)]} className="size-50" /></HeroArt>
              <HeroContent>
                <HeroEyebrow>playlist · yours · editing</HeroEyebrow>
                <HeroTitle>Late drives</HeroTitle>
                <HeroActions>
                  <Button variant="primary"><Play className="fill-current" />Play</Button>
                  <Button><Pencil />Rename</Button>
                  <Button size="icon" aria-label="More"><Ellipsis /></Button>
                </HeroActions>
              </HeroContent>
              <Facts>
                {[['tracks', '64'], ['length', '4 h 12 min'], ['updated', 'today']].map(([k, v]) => <Fact key={k}><FactLabel>{k}</FactLabel><FactValue>{v}</FactValue></Fact>)}
              </Facts>
            </Hero>
            <PageBody>
              <Pane tone="accent">
                <PaneLabel>tracks · drag to reorder</PaneLabel>
                <PaneContent className="gap-2">
                  {count > 0 && (
                    <SelectionBar aria-label={`${count} selected`}>
                      <SelectionCount>{count} selected</SelectionCount>
                      <Button size="sm" variant="ghost"><ListPlus />Play next</Button>
                      <Button size="sm" variant="ghost"><Plus />Add to…</Button>
                      <Button size="sm" variant="ghost" className="text-love"><Trash2 />Remove</Button>
                      <SelectionHint>esc to clear</SelectionHint>
                      <Button size="icon-sm" variant="ghost" aria-label="Clear selection" onPress={() => setSel(new Set())}><X /></Button>
                    </SelectionBar>
                  )}
                  {table}
                </PaneContent>
              </Pane>
            </PageBody>
          </Page>
          <ShellAside>
            <Pane>
              <PaneLabel>add tracks</PaneLabel>
              <PaneContent className="gap-2">
                <SearchField aria-label="Search to add"><Input placeholder="Search to add" /></SearchField>
                <span className="mt-2 font-mono text-cap text-fg3">suggested · from what's here</span>
                <div>
                  {['Kōwhai', 'Saddle', 'Low tide', 'Paddock', 'Harbour'].map((t, i) => (
                    <Item key={t}>
                      <Artwork src={cover(((i + 2) % 8) + 1)} size={32} />
                      <ItemContent><ItemTitle>{t}</ItemTitle><ItemDescription>Ana Kerei</ItemDescription></ItemContent>
                      <ItemActions><Button size="icon-sm" variant="ghost" aria-label={`Add ${t}`}><Plus /></Button></ItemActions>
                    </Item>
                  ))}
                </div>
              </PaneContent>
            </Pane>
          </ShellAside>
          <AppStatus>{count} selected · esc to clear</AppStatus>
        </Shell>
      }
      touch={
        <MobileShell>
          <MobileHeader>
            <MobileHeaderBack aria-label="Close"><X /></MobileHeaderBack>
            <MobileHeaderTitle>{count} selected</MobileHeaderTitle>
            <Button size="sm" variant="primary">Done</Button>
          </MobileHeader>
          <MobileBody>{table}</MobileBody>
          {count > 0 ? (
            <ActionBar aria-label="Selected tracks">
              <ActionBarButton><ListPlus />play next</ActionBarButton>
              <ActionBarButton><Plus />add to…</ActionBarButton>
              <ActionBarButton variant="danger"><Trash2 />remove</ActionBarButton>
            </ActionBar>
          ) : (
            <>
              <MobileDock><Dock /></MobileDock>
              <AppTabBar current="library" />
            </>
          )}
        </MobileShell>
      }
    />
  )
}

const meta = { title: 'Screens/Listener/Playlist edit', component: PlaylistEdit, parameters: { layout: 'fullscreen' } } satisfies Meta<typeof PlaylistEdit>
export default meta
export const Desktop = { ...desktop }
export const Phone = { ...phone }
