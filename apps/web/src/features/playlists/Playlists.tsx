import { useState } from 'react'
import { useNavigate } from '@tanstack/react-router'
import { useQueryClient } from '@tanstack/react-query'
import { useMe } from '@app/session'
import { ListMusic, Plus, Sparkles } from 'lucide-react'
import { api, ApiError, unwrap } from '@api/client'
import { playlistArtworkUrl } from '@api/media'
import { Tiles } from '@/components/tiles'
import { Button } from '@/components/ui/button'
import { Chip, ChipGroup } from '@/components/ui/chip'
import { Dialog, DialogBody, DialogFooter, DialogHeader, DialogTitle, Modal } from '@/components/ui/dialog'
import { Empty, EmptyDescription, EmptyIcon, EmptyTitle } from '@/components/ui/empty'
import { FieldDescription, FieldError, Input, Label, TextArea } from '@/components/ui/field'
import { Page, PageActions, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import { TextField } from '@/components/ui/text-field'
import { toast } from '@/components/ui/toast'
import type { TileView } from '@/lib/types'
import { player } from '@/player'
import { NewPlaylistDialog, useGenerate, useMixes, usePlaylists, type Mix, type MixKind, type PlaylistItem } from '@/playlists'

const href = (id: string) => `/playlists/${id}`

export const playlistTile = (p: PlaylistItem, mine: boolean): TileView => ({
  id: p.id,
  title: p.name,
  sub: `${p.entry_count} tracks${mine ? '' : ` · ${p.owner.username}`}`,
  cover: playlistArtworkUrl(p.id, p.revision, 200),
  href: href(p.id),
})

const kindLabel: Record<MixKind, string> = {
  daily_mix: 'daily mix', discover_weekly: 'discover weekly', on_repeat: 'on repeat', daylist: 'daylist',
  algotorial: 'for you', editorial_chart: 'chart', editorial_mood: 'mood', prompt: 'prompt',
}

export const mixTile = (m: Mix): TileView => ({
  id: m.id,
  title: m.name,
  sub: `${kindLabel[m.kind]} · ${m.entry_count} tracks${m.subscribed ? ' · following' : ''}`,
  cover: playlistArtworkUrl(m.id, undefined, 200),
  href: href(m.id),
})

function usePlayPlaylist() {
  const qc = useQueryClient()
  return async (id: string) => {
    const p = await qc.fetchQuery({ queryKey: ['playlists', 'one', id], queryFn: () => unwrap(api.GET('/api/v1/playlists/{id}', { params: { path: { id } } })) })
    player.play(p.entries.map((e) => e.track))
  }
}

// ---- your playlists

export interface PlaylistsViewProps {
  mine: TileView[]
  others: TileView[]
  following: TileView[]
  onNew?: () => void
  onPlay?: (id: string) => void
}

export function PlaylistsView({ mine, others, following, onNew, onPlay }: PlaylistsViewProps) {
  return (
    <Page aria-label="Playlists">
      <PageHeader>
        <PageHeading><PageTitle>Playlists</PageTitle></PageHeading>
        <PageActions><Button variant="primary" onPress={onNew}><Plus />New playlist</Button></PageActions>
      </PageHeader>
      <PageBody>
        <Pane>
          <PaneLabel>yours</PaneLabel>
          <PaneContent>
            {mine.length ? <Tiles items={mine} layout="wrap" onPlay={onPlay} /> : (
              <Empty>
                <EmptyIcon><ListMusic /></EmptyIcon>
                <EmptyTitle>No playlists yet</EmptyTitle>
                <EmptyDescription>Make one here, or pick tracks anywhere and use "Add to…".</EmptyDescription>
              </Empty>
            )}
          </PaneContent>
        </Pane>
        {following.length > 0 && (
          <Pane>
            <PaneLabel>mixes you follow</PaneLabel>
            <PaneContent><Tiles items={following} layout="wrap" onPlay={onPlay} /></PaneContent>
          </Pane>
        )}
        {others.length > 0 && (
          <Pane>
            <PaneLabel>shared with everyone</PaneLabel>
            <PaneContent><Tiles items={others} layout="wrap" onPlay={onPlay} /></PaneContent>
          </Pane>
        )}
      </PageBody>
    </Page>
  )
}

export function Playlists() {
  const playlists = usePlaylists()
  const mixes = useMixes()
  const navigate = useNavigate()
  const play = usePlayPlaylist()
  const [creating, setCreating] = useState(false)
  const mixIds = new Set(mixes.data?.items.map((m) => m.id))
  const items = (playlists.data?.items ?? []).filter((p) => !mixIds.has(p.id))
  const me = useMe().id
  return (
    <>
      <PlaylistsView
        mine={items.filter((p) => p.owner.id === me).map((p) => playlistTile(p, true))}
        others={items.filter((p) => p.owner.id !== me && p.public).map((p) => playlistTile(p, false))}
        following={(mixes.data?.items ?? []).filter((m) => m.subscribed).map(mixTile)}
        onNew={() => setCreating(true)}
        onPlay={(id) => void play(id)}
      />
      <NewPlaylistDialog isOpen={creating} onOpenChange={setCreating} onCreated={(id) => void navigate({ href: href(id) })} />
    </>
  )
}

// ---- mixes

export interface MixesViewProps {
  kinds: Array<[MixKind | 'all', string]>
  kind: MixKind | 'all'
  onKind: (kind: MixKind | 'all') => void
  mixes: TileView[]
  onPlay?: (id: string) => void
  onPrompt?: () => void
  unavailable?: boolean
}

export function MixesView({ kinds, kind, onKind, mixes, onPlay, onPrompt, unavailable }: MixesViewProps) {
  return (
    <Page aria-label="Mixes">
      <PageHeader>
        <PageHeading>
          <PageTitle>Mixes</PageTitle>
          <PageDescription>Playlists whio keeps fresh for you. Follow the ones you like.</PageDescription>
        </PageHeading>
        <PageActions><Button onPress={onPrompt}><Sparkles />Make one from a prompt</Button></PageActions>
      </PageHeader>
      <PageBody>
        <ChipGroup aria-label="Kind" selectedKeys={[kind]} onSelectionChange={(keys) => onKind([...keys][0] as MixKind | 'all')} data-scroll className="touch:px-4">
          {kinds.map(([id, label]) => <Chip key={id} id={id}>{label}</Chip>)}
        </ChipGroup>
        {unavailable ? (
          <Empty><EmptyIcon><Sparkles /></EmptyIcon><EmptyTitle>Mixes are off</EmptyTitle><EmptyDescription>This server doesn't run managed playlists.</EmptyDescription></Empty>
        ) : mixes.length ? <Tiles items={mixes} layout="wrap" onPlay={onPlay} /> : (
          <Empty><EmptyIcon><Sparkles /></EmptyIcon><EmptyTitle>None of these yet</EmptyTitle><EmptyDescription>They appear after the next refresh.</EmptyDescription></Empty>
        )}
      </PageBody>
    </Page>
  )
}

function PromptDialog({ isOpen, onOpenChange, onMade }: { isOpen: boolean; onOpenChange: (o: boolean) => void; onMade: (id: string) => void }) {
  const generate = useGenerate()
  const [prompt, setPrompt] = useState('')
  const [name, setName] = useState('')
  const [error, setError] = useState<string>()
  const close = () => { setPrompt(''); setName(''); setError(undefined); onOpenChange(false) }
  const submit = async () => {
    try {
      const made = await generate.mutateAsync({ prompt: prompt.trim(), name: name.trim() || null })
      toast({ message: `Making ${made.name}. It fills in over the next minute.` })
      onMade(made.id)
      close()
    } catch (e) {
      setError(e instanceof ApiError ? e.message : "Couldn't start that.")
    }
  }
  return (
    <Modal isOpen={isOpen} onOpenChange={(o) => (o ? onOpenChange(o) : close())}>
      <Dialog>
        <DialogHeader><DialogTitle>Make a mix from a prompt</DialogTitle></DialogHeader>
        <DialogBody>
          <TextField value={prompt} onChange={setPrompt} autoFocus isRequired isInvalid={!!error}>
            <Label>Prompt</Label>
            <TextArea rows={3} placeholder="slow, warm guitar music for a rainy sunday" />
            <FieldDescription>It refreshes every day with new picks.</FieldDescription>
            <FieldError>{error}</FieldError>
          </TextField>
          <TextField value={name} onChange={setName}>
            <Label>Name</Label>
            <Input placeholder="Optional" />
          </TextField>
        </DialogBody>
        <DialogFooter>
          <Button variant="ghost" slot="close">Cancel</Button>
          <Button variant="primary" isDisabled={!prompt.trim() || generate.isPending} onPress={submit}>Make it</Button>
        </DialogFooter>
      </Dialog>
    </Modal>
  )
}

const kinds: Array<[MixKind | 'all', string]> = [
  ['all', 'all'], ['daily_mix', 'daily mixes'], ['discover_weekly', 'discover'], ['on_repeat', 'on repeat'], ['daylist', 'daylist'],
  ['editorial_chart', 'charts'], ['editorial_mood', 'moods'], ['prompt', 'prompts'],
]

export function Mixes() {
  const [kind, setKind] = useState<MixKind | 'all'>('all')
  const mixes = useMixes(kind === 'all' ? undefined : kind)
  const navigate = useNavigate()
  const play = usePlayPlaylist()
  const [prompting, setPrompting] = useState(false)
  return (
    <>
      <MixesView
        kinds={kinds}
        kind={kind}
        onKind={setKind}
        mixes={(mixes.data?.items ?? []).map(mixTile)}
        unavailable={mixes.error instanceof ApiError && mixes.error.status === 503}
        onPlay={(id) => void play(id)}
        onPrompt={() => setPrompting(true)}
      />
      <PromptDialog isOpen={prompting} onOpenChange={setPrompting} onMade={(id) => void navigate({ href: href(id) })} />
    </>
  )
}
