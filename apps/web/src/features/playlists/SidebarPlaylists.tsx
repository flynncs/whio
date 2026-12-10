import { useState } from 'react'
import { useNavigate } from '@tanstack/react-router'
import { playlistArtworkUrl } from '@api/media'
import { Artwork } from '@/components/ui/artwork'
import { PaneAction, PaneLabel } from '@/components/ui/pane'
import { SidebarGroup, SidebarGroupContent, SidebarItem, SidebarItemBadge, SidebarItemLabel } from '@/components/ui/shell'
import { NewPlaylistDialog, useMixes, usePlaylists } from '@/playlists'

/** the sidebar's playlist group: mixes you follow, then your playlists. "+ new" makes one. */
export function SidebarPlaylists({ path }: { path: string }) {
  const playlists = usePlaylists()
  const mixes = useMixes()
  const navigate = useNavigate()
  const [creating, setCreating] = useState(false)
  const following = (mixes.data?.items ?? []).filter((m) => m.subscribed)
  const followingIds = new Set(following.map((m) => m.id))
  const items = [
    ...following.map((m) => ({ id: m.id, name: m.name, count: m.entry_count, cover: playlistArtworkUrl(m.id, undefined, 24) })),
    ...(playlists.data?.items ?? []).filter((p) => !followingIds.has(p.id)).map((p) => ({ id: p.id, name: p.name, count: p.entry_count, cover: playlistArtworkUrl(p.id, p.revision, 24) })),
  ]
  return (
    <SidebarGroup aria-label="Playlists" className="min-h-0">
      <PaneLabel>playlists</PaneLabel>
      <PaneAction onPress={() => setCreating(true)}>+ new</PaneAction>
      <SidebarGroupContent className="overflow-auto">
        {items.map((p) => (
          <SidebarItem key={p.id} href={`/playlists/${p.id}`} aria-current={path === `/playlists/${p.id}` ? 'page' : undefined}>
            <Artwork src={p.cover} size={24} />
            <SidebarItemLabel>{p.name}</SidebarItemLabel>
            <SidebarItemBadge>{p.count}</SidebarItemBadge>
          </SidebarItem>
        ))}
      </SidebarGroupContent>
      <NewPlaylistDialog isOpen={creating} onOpenChange={setCreating} onCreated={(id) => void navigate({ href: `/playlists/${id}` })} />
    </SidebarGroup>
  )
}

