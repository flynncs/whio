// queries and mutations for playlists and the managed mixes.
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { api, unwrap, type Schemas } from '@api/client'

export type PlaylistItem = Schemas['PlaylistItem']
export type PlaylistDetail = Schemas['PlaylistDetailResponse']
export type Mix = Schemas['DiscoverablePlaylistItem']
export type MixKind = Schemas['ManagedKindParam']

const keys = {
  all: ['playlists'] as const,
  list: ['playlists', 'list'] as const,
  one: (id: string) => ['playlists', 'one', id] as const,
  mixes: (kind?: MixKind) => ['playlists', 'mixes', kind ?? 'all'] as const,
}

export const usePlaylists = () =>
  useQuery({ queryKey: keys.list, queryFn: () => unwrap(api.GET('/api/v1/playlists', { params: { query: { limit: 500 } } })) })

export const usePlaylist = (id: string) =>
  useQuery({ queryKey: keys.one(id), queryFn: () => unwrap(api.GET('/api/v1/playlists/{id}', { params: { path: { id } } })) })

export const useMixes = (kind?: MixKind) =>
  useQuery({
    queryKey: keys.mixes(kind),
    queryFn: () => unwrap(api.GET('/api/v1/playlists/discover', { params: { query: { kind, limit: 200 } } })),
  })

function useInvalidate() {
  const qc = useQueryClient()
  return () => qc.invalidateQueries({ queryKey: keys.all })
}

export function useCreatePlaylist() {
  const done = useInvalidate()
  return useMutation({
    mutationFn: (body: Schemas['CreateRequest']) => unwrap(api.POST('/api/v1/playlists', { body })),
    onSuccess: done,
  })
}

export function useEditPlaylist() {
  const done = useInvalidate()
  return useMutation({
    mutationFn: ({ id, ...body }: Schemas['EditRequest'] & { id: string }) =>
      unwrap(api.PATCH('/api/v1/playlists/{id}', { params: { path: { id } }, body })),
    onSettled: done,
  })
}

export function useMoveEntry() {
  const done = useInvalidate()
  return useMutation({
    mutationFn: ({ id, entry, before, revision }: { id: string; entry: string; before: number; revision?: number }) =>
      unwrap(api.POST('/api/v1/playlists/{id}/entries/{entry_id}/move', { params: { path: { id, entry_id: entry } }, body: { before, revision } })),
    onSettled: done,
  })
}

export function useDeletePlaylist() {
  const done = useInvalidate()
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE('/api/v1/playlists/{id}', { params: { path: { id } } })),
    onSuccess: done,
  })
}

export function useForkPlaylist() {
  const done = useInvalidate()
  return useMutation({
    mutationFn: ({ id, name }: { id: string; name?: string }) =>
      unwrap(api.POST('/api/v1/playlists/{id}/fork', { params: { path: { id } }, body: name ? { name } : {} })),
    onSuccess: done,
  })
}

export function useFollow() {
  const done = useInvalidate()
  return useMutation({
    mutationFn: ({ id, follow }: { id: string; follow: boolean }) =>
      follow
        ? unwrap(api.PUT('/api/v1/playlists/{id}/subscription', { params: { path: { id } } }))
        : unwrap(api.DELETE('/api/v1/playlists/{id}/subscription', { params: { path: { id } } })),
    onSuccess: done,
  })
}

export function useRefresh() {
  const done = useInvalidate()
  return useMutation({
    mutationFn: (id: string) => unwrap(api.POST('/api/v1/playlists/{id}/refresh', { params: { path: { id } } })),
    onSuccess: done,
  })
}

export function useGenerate() {
  const done = useInvalidate()
  return useMutation({
    mutationFn: (body: Schemas['GenerateRequest']) => unwrap(api.POST('/api/v1/playlists/generate', { body })),
    onSuccess: done,
  })
}
