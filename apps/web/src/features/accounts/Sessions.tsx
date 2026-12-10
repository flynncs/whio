import { Badge, Button, EmptyState, Page, PageHeader, Pane, StatusRow, relativeTime, shortDate, toast } from '@ui'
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

  const header = (
    <PageHeader title="Sessions" description="Browsers signed in to whio as you. Apps use facade accounts instead, so they aren't listed here."
      actions={<>
        <Button isDisabled={others === 0 || endOthers.isPending} onPress={endAllOthers}>Sign out other browsers</Button>
        <Button variant="ghost" tone="danger" icon="x" isDisabled={signOut.isPending} onPress={() => signOut.mutate(undefined, { onError: (e) => fail(e, 'sign out') })}>Sign out</Button>
      </>} />
  )

  return (
    <Page label="Sessions" header={header}>
      <Pane label={sessions.data ? `browsers · ${sessions.data.length}` : 'browsers'}>
        {sessions.isError ? (
          <EmptyState icon="warn" title="Couldn't load sessions" body="The server didn't answer." action={<Button onPress={() => sessions.refetch()}>Try again</Button>} />
        ) : sessions.data?.map((s) => (
          <StatusRow key={s.id} tone={s.current ? 'accent' : 'ok'}
            title={s.current ? 'This browser' : `Signed in ${shortDate(s.created_at)}`}
            detail={`last seen ${relativeTime(s.last_seen_at)} · ends ${relativeTime(s.ends_at)} if unused`}
            action={s.current ? <Badge tone="accent">you're here</Badge> : (
              <Button size="sm" variant="ghost" tone="danger" isDisabled={end.isPending}
                onPress={() => end.mutate(s.id, { onSuccess: () => toast({ message: 'Signed that browser out' }), onError: (e) => fail(e, 'sign it out') })}>Sign out</Button>
            )} />
        ))}
      </Pane>
    </Page>
  )
}
