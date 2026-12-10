import { TriangleAlert, X } from 'lucide-react'
import { Badge, StatusDot } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Empty, EmptyDescription, EmptyIcon, EmptyTitle } from '@/components/ui/empty'
import { Item, ItemActions, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { Page, PageActions, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import { toast } from '@/components/ui/toast'
import { relativeTime, shortDate } from '@/lib/format'
import { ApiError } from '@api/client'
import { useEndOtherSessions, useEndSession, useSessions, useSignOut } from './api'

export function Sessions() {
  const sessions = useSessions()
  const end = useEndSession()
  const endOthers = useEndOtherSessions()
  const signOut = useSignOut()
  const others = sessions.data?.filter((s) => !s.current).length ?? 0

  const fail = (e: unknown, what: string) => toast({ message: e instanceof ApiError ? e.message : `Couldn't ${what}`, tone: 'bad' })
  const endAllOthers = async () => {
    try {
      const { ended } = await endOthers.mutateAsync()
      toast({ message: ended === 1 ? 'Signed out 1 other browser' : `Signed out ${ended} other browsers` })
    } catch (e) { fail(e, 'sign the others out') }
  }

  return (
    <Page aria-label="Sessions">
      <PageHeader>
        <PageHeading>
          <PageTitle>Sessions</PageTitle>
          <PageDescription>Browsers signed in to whio as you. Apps use facade accounts instead, so they aren't listed here.</PageDescription>
        </PageHeading>
        <PageActions>
          <Button isDisabled={others === 0 || endOthers.isPending} onPress={endAllOthers}>Sign out other browsers</Button>
          <Button variant="ghost" className="text-love" isDisabled={signOut.isPending} onPress={() => signOut.mutate(undefined, { onError: (e) => fail(e, 'sign out') })}><X />Sign out</Button>
        </PageActions>
      </PageHeader>
      <PageBody>
        <Pane>
          <PaneLabel>{sessions.data ? `browsers · ${sessions.data.length}` : 'browsers'}</PaneLabel>
          <PaneContent>
            {sessions.isError ? (
              <Empty>
                <EmptyIcon><TriangleAlert /></EmptyIcon>
                <EmptyTitle>Couldn't load sessions</EmptyTitle>
                <EmptyDescription>The server didn't answer.</EmptyDescription>
                <Button onPress={() => sessions.refetch()}>Try again</Button>
              </Empty>
            ) : sessions.data?.map((s) => (
              <Item key={s.id} size="status">
                <StatusDot tone={s.current ? 'accent' : 'ok'} />
                <ItemContent>
                  <ItemTitle>{s.current ? 'This browser' : `Signed in ${shortDate(s.created_at)}`}</ItemTitle>
                  <ItemDescription>last seen {relativeTime(s.last_seen_at)} · ends {relativeTime(s.ends_at)} if unused</ItemDescription>
                </ItemContent>
                <ItemActions>
                  {s.current ? <Badge tone="accent">you're here</Badge> : (
                    <Button size="sm" variant="ghost" className="text-love" isDisabled={end.isPending}
                      onPress={() => end.mutate(s.id, { onSuccess: () => toast({ message: 'Signed that browser out' }), onError: (e) => fail(e, 'sign it out') })}>
                      Sign out
                    </Button>
                  )}
                </ItemActions>
              </Item>
            ))}
          </PaneContent>
        </Pane>
      </PageBody>
    </Page>
  )
}
