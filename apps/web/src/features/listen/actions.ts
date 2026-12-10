// play an album or an artist from a tile, fetching its tracks first.
import { useQueryClient, type QueryClient } from '@tanstack/react-query'
import { api, unwrap } from '@api/client'
import { player } from '@/player'

const album = (qc: QueryClient, id: string) =>
  qc.fetchQuery({ queryKey: ['library', 'album', id], queryFn: () => unwrap(api.GET('/api/v1/library/albums/{id}', { params: { path: { id } } })) })

const artistTracks = (qc: QueryClient, id: string) => {
  const query = { artists_id: id, order: 'album', limit: 500 } as const
  return qc.fetchQuery({ queryKey: ['library', 'tracks', query], queryFn: () => unwrap(api.GET('/api/v1/library/tracks', { params: { query } })) })
}

export function usePlayFrom() {
  const qc = useQueryClient()
  return {
    album: async (id: string, shuffle = false) => {
      const { tracks } = await album(qc, id)
      if (shuffle) player.shuffleAll(tracks)
      else player.play(tracks)
    },
    artist: async (id: string, shuffle = false) => {
      const { items } = await artistTracks(qc, id)
      if (shuffle) player.shuffleAll(items)
      else player.play(items)
    },
  }
}
