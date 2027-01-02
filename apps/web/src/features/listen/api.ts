// queries for the library, search and history.
import { keepPreviousData, useInfiniteQuery, useQuery } from '@tanstack/react-query'
import { api, unwrap } from '@api/client'
import type { paths } from '@api/schema'

type Query<P extends keyof paths> = paths[P] extends { get: { parameters: { query?: infer Q } } } ? NonNullable<Q> : never
export type TrackQuery = Query<'/api/v1/library/tracks'>
export type AlbumQuery = Query<'/api/v1/library/albums'>
export type ArtistQuery = Query<'/api/v1/library/artists'>
export type HistoryQuery = Query<'/api/v1/history'>

const PAGE = 60

/** the next offset of a paged list, or undefined at the end. */
const nextOffset = <P extends { total: number; items: unknown[] }>(last: P, pages: P[]) => {
  const loaded = pages.reduce((n, p) => n + p.items.length, 0)
  return loaded < last.total ? loaded : undefined
}

export const useTracks = (query: TrackQuery, enabled = true) =>
  useQuery({
    queryKey: ['library', 'tracks', query],
    queryFn: () => unwrap(api.GET('/api/v1/library/tracks', { params: { query } })),
    enabled,
  })

export const useAlbums = (query: AlbumQuery, enabled = true) =>
  useQuery({
    queryKey: ['library', 'albums', query],
    queryFn: () => unwrap(api.GET('/api/v1/library/albums', { params: { query } })),
    enabled,
  })

export const useArtists = (query: ArtistQuery, enabled = true) =>
  useQuery({
    queryKey: ['library', 'artists', query],
    queryFn: () => unwrap(api.GET('/api/v1/library/artists', { params: { query } })),
    enabled,
  })

export const useTrackPages = (query: TrackQuery, enabled = true) =>
  useInfiniteQuery({
    queryKey: ['library', 'tracks', 'pages', query],
    queryFn: ({ pageParam }) => unwrap(api.GET('/api/v1/library/tracks', { params: { query: { ...query, limit: PAGE, offset: pageParam } } })),
    initialPageParam: 0,
    getNextPageParam: nextOffset,
    placeholderData: keepPreviousData,
    enabled,
  })

export const useAlbumPages = (query: AlbumQuery, enabled = true) =>
  useInfiniteQuery({
    queryKey: ['library', 'albums', 'pages', query],
    queryFn: ({ pageParam }) => unwrap(api.GET('/api/v1/library/albums', { params: { query: { ...query, limit: PAGE, offset: pageParam } } })),
    initialPageParam: 0,
    getNextPageParam: nextOffset,
    placeholderData: keepPreviousData,
    enabled,
  })

export const useArtistPages = (query: ArtistQuery, enabled = true) =>
  useInfiniteQuery({
    queryKey: ['library', 'artists', 'pages', query],
    queryFn: ({ pageParam }) => unwrap(api.GET('/api/v1/library/artists', { params: { query: { ...query, limit: PAGE, offset: pageParam } } })),
    initialPageParam: 0,
    getNextPageParam: nextOffset,
    placeholderData: keepPreviousData,
    enabled,
  })

export const useAlbum = (id: string) =>
  useQuery({
    queryKey: ['library', 'album', id],
    queryFn: () => unwrap(api.GET('/api/v1/library/albums/{id}', { params: { path: { id } } })),
  })

export const useArtist = (id: string) =>
  useQuery({
    queryKey: ['library', 'artist', id],
    queryFn: () => unwrap(api.GET('/api/v1/library/artists/{id}', { params: { path: { id } } })),
  })

export const useHistory = (query: HistoryQuery = {}) =>
  useInfiniteQuery({
    queryKey: ['history', query],
    queryFn: ({ pageParam }) => unwrap(api.GET('/api/v1/history', { params: { query: { ...query, limit: PAGE, offset: pageParam } } })),
    initialPageParam: 0,
    getNextPageParam: nextOffset,
  })

export const useSearch = (query: string) =>
  useQuery({
    queryKey: ['search', query],
    queryFn: () => unwrap(api.POST('/catalogue/search', { body: { query, limit: 25 } })),
    enabled: query.trim().length > 0,
    placeholderData: keepPreviousData,
  })
