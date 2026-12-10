import { createContext, useContext, type ReactNode } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Button, EmptyState, Splash, toast } from '@ui'
import { api, isUnauthorized, unwrap, type Schemas } from '@api/client'

export type Me = Schemas['Me']

const MeContext = createContext<Me | null>(null)

/** the signed-in user. only usable under <SessionGate>. */
export function useMe(): Me {
  const me = useContext(MeContext)
  if (!me) throw new Error('useMe outside <SessionGate>')
  return me
}

export const meQuery = {
  queryKey: ['me'],
  queryFn: async (): Promise<Me | null> => {
    try {
      return await unwrap(api.GET('/api/v1/me'))
    } catch (e) {
      if (isUnauthorized(e)) return null
      throw e
    }
  },
}

/** off to the identity provider. checks first, so a server without sign-in configured gets a message instead of a json 404. */
export async function signIn() {
  const back = window.location.pathname + window.location.search
  const url = `/auth/login?return_to=${encodeURIComponent(back)}`
  const probe = await fetch(url, { redirect: 'manual', credentials: 'same-origin' }).catch(() => null)
  if (probe && probe.status === 404) {
    toast({ message: "Sign-in isn't set up on this server. Set the WHIO_OIDC_* settings.", tone: 'bad' })
    return
  }
  window.location.assign(url)
}

/** shows sign-in until there's a session, then renders the app. */
export function SessionGate({ children }: { children: ReactNode }) {
  const me = useQuery(meQuery)
  if (me.isPending) return <Splash />
  if (me.isError) {
    return (
      <Splash>
        <EmptyState icon="warn" title="Can't reach whio" body="The server didn't answer. Check it's running, then try again." action={<Button onPress={() => me.refetch()}>Try again</Button>} />
      </Splash>
    )
  }
  if (!me.data) {
    return (
      <Splash>
        <EmptyState icon="key" title="Sign in to whio" body="You'll sign in with your identity provider, then come straight back here." action={<Button variant="primary" onPress={signIn}>Sign in</Button>} />
      </Splash>
    )
  }
  return <MeContext.Provider value={me.data}>{children}</MeContext.Provider>
}
