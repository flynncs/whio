// queries and mutations for the signed-in user's own account.
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { api, unwrap, type Schemas } from '@api/client'

export type FacadeAccount = Schemas['FacadeAccount']
export type FacadeKind = Schemas['FacadeKind']
export type Session = Schemas['Session']
export type CurationPreferences = Schemas['CurationPreferencesDto']

const keys = {
  facades: ['me', 'facade-accounts'] as const,
  sessions: ['me', 'sessions'] as const,
  preferences: ['me', 'curation-preferences'] as const,
}

export const useFacadeAccounts = () =>
  useQuery({ queryKey: keys.facades, queryFn: () => unwrap(api.GET('/api/v1/me/facade-accounts')) })

export function useCreateFacadeAccount() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: Schemas['NewFacadeAccount']) => unwrap(api.POST('/api/v1/me/facade-accounts', { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.facades }),
  })
}

export const useRotatePassword = () =>
  useMutation({
    mutationFn: (id: string) => unwrap(api.POST('/api/v1/me/facade-accounts/{id}/password', { params: { path: { id } } })),
  })

export function useRevokeFacadeAccount() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE('/api/v1/me/facade-accounts/{id}', { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.facades }),
  })
}

export const useSessions = () =>
  useQuery({ queryKey: keys.sessions, queryFn: () => unwrap(api.GET('/api/v1/me/sessions')) })

export function useEndSession() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE('/api/v1/me/sessions/{id}', { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.sessions }),
  })
}

export function useEndOtherSessions() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: () => unwrap(api.DELETE('/api/v1/me/sessions')),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.sessions }),
  })
}

export function useSignOut() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: () => unwrap(api.POST('/auth/logout')),
    onSuccess: () => {
      qc.clear()
      qc.setQueryData(['me'], null)
    },
  })
}

export const usePreferences = () =>
  useQuery({ queryKey: keys.preferences, queryFn: () => unwrap(api.GET('/api/v1/me/curation-preferences')) })

export function useSavePreferences() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: Schemas['UpdateCurationPreferencesDto']) => unwrap(api.PUT('/api/v1/me/curation-preferences', { body })),
    onSuccess: (data) => qc.setQueryData(keys.preferences, data),
  })
}

/** copy to the clipboard and say so. */
export async function copy(text: string, what: string, toast: (t: { message: string; tone?: 'ok' | 'bad' }) => void) {
  try {
    await navigator.clipboard.writeText(text)
    toast({ message: `Copied ${what}` })
  } catch {
    toast({ message: `Couldn't copy ${what}. Select it and copy by hand.`, tone: 'bad' })
  }
}
