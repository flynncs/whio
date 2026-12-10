import { createContext, useContext, type ReactNode } from 'react'
import { useQuery } from '@tanstack/react-query'
import { KeyRound, TriangleAlert } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Empty, EmptyDescription, EmptyIcon, EmptyTitle } from '@/components/ui/empty'
import { Pane } from '@/components/ui/pane'
import { Splash, SplashBox } from '@/components/ui/splash'
import { toast } from '@/components/ui/toast'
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
        <SplashBox>
          <Pane>
            <Empty>
              <EmptyIcon><TriangleAlert /></EmptyIcon>
              <EmptyTitle>Can't reach whio</EmptyTitle>
              <EmptyDescription>The server didn't answer. Check it's running, then try again.</EmptyDescription>
              <Button onPress={() => me.refetch()}>Try again</Button>
            </Empty>
          </Pane>
        </SplashBox>
      </Splash>
    )
  }
  if (!me.data) {
    return (
      <Splash>
        <SplashBox>
          <Pane>
            <Empty>
              <EmptyIcon><KeyRound /></EmptyIcon>
              <EmptyTitle>Sign in to whio</EmptyTitle>
              <EmptyDescription>You'll sign in with your identity provider, then come straight back here.</EmptyDescription>
              <Button variant="primary" onPress={signIn}>Sign in</Button>
            </Empty>
          </Pane>
        </SplashBox>
      </Splash>
    )
  }
  return <MeContext.Provider value={me.data}>{children}</MeContext.Provider>
}
