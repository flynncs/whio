import { useState, type ReactNode } from 'react'
import { useNavigate, useParams } from '@tanstack/react-router'
import { useQuery } from '@tanstack/react-query'
import { CopyPlus, Ellipsis, ListPlus, Pencil, Play, Plus, RefreshCw, Shuffle, Trash2, X } from 'lucide-react'
import { api, ApiError, unwrap } from '@api/client'
import { artworkUrl, clock, length, playlistArtworkUrl, toTrackView, type Track } from '@api/media'
import { TrackTable } from '@/components/track-table'
import { Artwork } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { Dialog, DialogBody, DialogFooter, DialogHeader, DialogTitle, Modal } from '@/components/ui/dialog'
import { Empty, EmptyDescription, EmptyIcon, EmptyTitle } from '@/components/ui/empty'
import { Fact, FactLabel, FactValue, Facts } from '@/components/ui/facts'
import { FieldError, Input, Label } from '@/components/ui/field'
import { Hero, HeroActions, HeroArt, HeroContent, HeroEyebrow, HeroTitle } from '@/components/ui/hero'
import { Item, ItemActions, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { Menu, MenuItem, MenuPopover, MenuSeparator, MenuTrigger } from '@/components/ui/menu'
import { Page, PageBody } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import { SearchField } from '@/components/ui/search-field'
import { TextField } from '@/components/ui/text-field'
import { toast } from '@/components/ui/toast'
import { SelectionBar, SelectionCount, SelectionHint } from '@/components/ui/toolbar'
import { relativeTime } from '@/lib/format'
import type { TrackView } from '@/lib/types'
import { currentTrack, player, usePlayer } from '@/player'
import { AddToPlaylist, useDeletePlaylist, useEditPlaylist, useFollow, useForkPlaylist, useMixes, useMoveEntry, usePlaylist, useRefresh } from '@/playlists'

type Key = string | number

export interface PlaylistViewProps {
  title: string
  eyebrow: string
  comment?: string | null
  cover?: string
  facts: Array<[string, string]>
  /** rows keyed by entry id */
  tracks: TrackView[]
  playingId?: string
  editable?: boolean
  /** header buttons after play and shuffle */
  actions?: ReactNode
  /** extra buttons for the selected entries, e.g. "add to…" */
  selectionActions?: (entryIds: string[]) => ReactNode
  onPlay?: (index: number) => void
  onShuffle?: () => void
  onPlayNext?: (entryIds: string[]) => void
  onRemove?: (entryIds: string[]) => void
  onReorder?: (entryIds: string[], target: string, position: 'before' | 'after') => void
  /** opens "add tracks"; shown in the empty state */
  onAdd?: () => void
}

export function PlaylistView({ title, eyebrow, comment, cover, facts, tracks, playingId, editable, actions, selectionActions, onPlay, onShuffle, onPlayNext, onRemove, onReorder, onAdd }: PlaylistViewProps) {
  const [selected, setSelected] = useState<Set<Key>>(new Set())
  const ids = [...selected].map(String)
  const clear = () => setSelected(new Set())
  return (
    <Page aria-label={title}>
      <Pane surface="wash" className="flex-none">
        <Hero>
          <HeroArt><Artwork src={cover} size={200} lift alt={`Cover of ${title}`} /></HeroArt>
          <HeroContent>
            <HeroEyebrow>{eyebrow}</HeroEyebrow>
            <HeroTitle>{title}</HeroTitle>
            {comment && <p className="text-small text-fg2">{comment}</p>}
            <HeroActions>
              <Button variant="primary" onPress={() => onPlay?.(0)} isDisabled={!tracks.length}><Play className="fill-current" />Play</Button>
              <Button onPress={onShuffle} isDisabled={!tracks.length}><Shuffle />Shuffle</Button>
              {actions}
            </HeroActions>
          </HeroContent>
          <Facts>{facts.map(([k, v]) => <Fact key={k}><FactLabel>{k}</FactLabel><FactValue>{v}</FactValue></Fact>)}</Facts>
        </Hero>
      </Pane>
      <PageBody>
        <Pane tone={editable ? 'accent' : undefined}>
          <PaneLabel>{editable && tracks.length > 1 ? 'tracks · drag to reorder' : 'tracks'}</PaneLabel>
          <PaneContent className="gap-2">
            {tracks.length === 0 ? (
              <Empty>
                <EmptyIcon><ListPlus /></EmptyIcon>
                <EmptyTitle>No tracks yet</EmptyTitle>
                <EmptyDescription>{editable ? 'Add some from search, or from an album with "Add to…".' : 'This one fills in when it next refreshes.'}</EmptyDescription>
                {editable && onAdd && <Button onPress={onAdd}><Plus />Add tracks</Button>}
              </Empty>
            ) : (
              <>
                {selected.size > 0 && (
                  <SelectionBar aria-label={`${selected.size} selected`}>
                    <SelectionCount className="whitespace-nowrap">{selected.size} selected</SelectionCount>
                    <Button size="sm" variant="ghost" onPress={() => { onPlayNext?.(ids); clear() }}><ListPlus />Play next</Button>
                    {selectionActions?.(ids)}
                    {editable && <Button size="sm" variant="ghost" className="text-love" onPress={() => { onRemove?.(ids); clear() }}><Trash2 />Remove</Button>}
                    <SelectionHint className="touch:hidden">esc to clear</SelectionHint>
                    <Button size="icon-sm" variant="ghost" aria-label="Clear selection" onPress={clear}><X /></Button>
                  </SelectionBar>
                )}
                <TrackTable
                  tracks={tracks}
                  aria-label={title}
                  columns={['album', 'heart']}
                  art
                  playingId={playingId}
                  selectionMode="multiple"
                  selectedKeys={selected}
                  onSelectionChange={(keys) => setSelected(keys === 'all' ? new Set(tracks.map((t) => t.id)) : new Set(keys))}
                  onPlay={(id) => onPlay?.(tracks.findIndex((t) => t.id === id))}
                  onReorder={editable && onReorder ? (keys, target, position) => onReorder([...keys].map(String), String(target), position) : undefined}
                />
              </>
            )}
          </PaneContent>
        </Pane>
      </PageBody>
    </Page>
  )
}

// ---- dialogs

function RenameDialog({ isOpen, onOpenChange, name, comment, onSave }: {
  isOpen: boolean
  onOpenChange: (open: boolean) => void
  name: string
  comment?: string | null
  onSave: (name: string, comment: string | null) => Promise<void>
}) {
  const [draft, setDraft] = useState(name)
  const [note, setNote] = useState(comment ?? '')
  const [error, setError] = useState<string>()
  const save = async () => {
    try {
      await onSave(draft.trim(), note.trim() || null)
      onOpenChange(false)
    } catch {
      setError("Couldn't save. Use a name of 1 to 255 characters.")
    }
  }
  return (
    <Modal isOpen={isOpen} onOpenChange={(o) => { if (o) { setDraft(name); setNote(comment ?? ''); setError(undefined) } onOpenChange(o) }}>
      <Dialog>
        <DialogHeader><DialogTitle>Rename playlist</DialogTitle></DialogHeader>
        <DialogBody>
          <TextField value={draft} onChange={setDraft} autoFocus isRequired isInvalid={!!error}>
            <Label>Name</Label>
            <Input />
            <FieldError>{error}</FieldError>
          </TextField>
          <TextField value={note} onChange={setNote}>
            <Label>Description</Label>
            <Input placeholder="Optional" />
          </TextField>
        </DialogBody>
        <DialogFooter>
          <Button variant="ghost" slot="close">Cancel</Button>
          <Button variant="primary" isDisabled={!draft.trim()} onPress={save}>Save</Button>
        </DialogFooter>
      </Dialog>
    </Modal>
  )
}

function DeleteDialog({ isOpen, onOpenChange, name, onDelete }: { isOpen: boolean; onOpenChange: (open: boolean) => void; name: string; onDelete: () => void }) {
  return (
    <Modal isOpen={isOpen} onOpenChange={onOpenChange}>
      <Dialog>
        <DialogHeader><DialogTitle>Delete {name}?</DialogTitle></DialogHeader>
        <DialogBody><p>The playlist goes for good. The tracks stay in your library.</p></DialogBody>
        <DialogFooter>
          <Button variant="ghost" slot="close">Cancel</Button>
          <Button variant="danger" onPress={onDelete}>Delete</Button>
        </DialogFooter>
      </Dialog>
    </Modal>
  )
}

type Hit = { id: string; title: string; artists: string[]; duration_ms?: number | null }

/** search the catalogue and add tracks one by one. */
export function AddTracksView({ query, onQuery, hits, added, onAdd }: { query: string; onQuery: (q: string) => void; hits: Hit[]; added: Set<string>; onAdd: (id: string) => void }) {
  return (
    <>
      <SearchField aria-label="Search to add" value={query} onChange={onQuery} autoFocus><Input placeholder="Search to add" /></SearchField>
      <div className="flex min-h-0 flex-col overflow-auto">
        {hits.map((t) => (
          <Item key={t.id}>
            <Artwork src={artworkUrl(t.id, 'track', 32)} size={32} />
            <ItemContent><ItemTitle>{t.title}</ItemTitle><ItemDescription>{t.artists.join(', ')} · {clock(t.duration_ms)}</ItemDescription></ItemContent>
            <ItemActions>
              <Button size="icon-sm" variant="ghost" aria-label={added.has(t.id) ? `Added ${t.title}` : `Add ${t.title}`} isDisabled={added.has(t.id)} onPress={() => onAdd(t.id)}><Plus /></Button>
            </ItemActions>
          </Item>
        ))}
        {query.trim() && !hits.length && <p className="py-4 text-center text-small text-fg3">Nothing found</p>}
      </div>
    </>
  )
}

function AddTracksDialog({ isOpen, onOpenChange, onAdd }: { isOpen: boolean; onOpenChange: (open: boolean) => void; onAdd: (id: string) => Promise<void> }) {
  const [query, setQuery] = useState('')
  const [added, setAdded] = useState<Set<string>>(new Set())
  const q = query.trim()
  const hits = useQuery({
    queryKey: ['search', q],
    queryFn: () => unwrap(api.POST('/catalogue/search', { body: { query: q, limit: 25 } })),
    enabled: isOpen && q.length > 1,
  })
  return (
    <Modal isOpen={isOpen} onOpenChange={(o) => { if (!o) { setQuery(''); setAdded(new Set()) } onOpenChange(o) }}>
      <Dialog>
        <DialogHeader><DialogTitle>Add tracks</DialogTitle></DialogHeader>
        <DialogBody className="max-h-[60vh]">
          <AddTracksView
            query={query}
            onQuery={setQuery}
            hits={q.length > 1 ? hits.data?.results ?? [] : []}
            added={added}
            onAdd={(id) => void onAdd(id).then(() => setAdded((s) => new Set(s).add(id)))}
          />
        </DialogBody>
        <DialogFooter><Button variant="primary" slot="close">Done</Button></DialogFooter>
      </Dialog>
    </Modal>
  )
}

// ---- the screen

const conflict = (e: unknown) => e instanceof ApiError && e.status === 409

export function Playlist() {
  const { id } = useParams({ strict: false }) as { id: string }
  const playlist = usePlaylist(id)
  const mixes = useMixes()
  const edit = useEditPlaylist()
  const move = useMoveEntry()
  const remove = useDeletePlaylist()
  const fork = useForkPlaylist()
  const follow = useFollow()
  const refresh = useRefresh()
  const navigate = useNavigate()
  const playingTrack = usePlayer((s) => currentTrack(s)?.id)
  const [dialog, setDialog] = useState<'rename' | 'delete' | 'add'>()

  if (playlist.error) {
    return (
      <Page aria-label="Playlist">
        <Pane><PaneContent><Empty><EmptyTitle>Couldn't load this playlist</EmptyTitle><EmptyDescription>{playlist.error.message}</EmptyDescription></Empty></PaneContent></Pane>
      </Page>
    )
  }
  if (!playlist.data) return <Page aria-label="Playlist" />

  const p = playlist.data
  const mix = mixes.data?.items.find((m) => m.id === p.id)
  const entries = p.entries
  const tracks: Track[] = entries.map((e) => e.track)
  const byEntry = new Map(entries.map((e) => [e.entry_id, e]))
  const pick = (entryIds: string[]) => entryIds.map((e) => byEntry.get(e)!.track)
  const failed = (e: unknown, what: string) => {
    toast({ message: conflict(e) ? 'The playlist changed somewhere else. Showing the latest.' : `Couldn't ${what}.`, tone: 'bad' })
  }
  const total = tracks.reduce((ms, t) => ms + (t.duration_ms ?? 0), 0)
  const playingEntry = entries.find((e) => e.track.id === playingTrack)?.entry_id

  return (
    <>
      <PlaylistView
        title={p.name}
        eyebrow={p.editable ? 'playlist · yours' : mix ? `mix · ${mix.kind.replace(/_/g, ' ')}${mix.subscribed ? ' · following' : ''}` : `playlist · by ${p.owner.username}`}
        comment={p.comment}
        cover={playlistArtworkUrl(p.id, p.revision, 200)}
        facts={[['tracks', String(p.entry_count)], ['length', length(total)], ['updated', relativeTime(mix?.last_refreshed_at ?? p.updated_at)]]}
        tracks={entries.map((e) => ({ ...toTrackView(e.track), id: e.entry_id }))}
        playingId={playingEntry}
        editable={p.editable}
        onPlay={(i) => player.play(tracks, i)}
        onShuffle={() => player.shuffleAll(tracks)}
        onPlayNext={(ids) => player.playNext(pick(ids))}
        onRemove={(ids) => edit.mutate({ id: p.id, revision: p.revision, removals: ids }, { onError: (e) => failed(e, 'remove those') })}
        onReorder={(ids, target, position) => {
          // the move api takes one entry at a time: "put it before position n"
          const at = byEntry.get(target)!.position + (position === 'after' ? 1 : 0)
          move.mutate({ id: p.id, entry: ids[0], before: at, revision: p.revision }, { onError: (e) => failed(e, 'move that') })
        }}
        onAdd={() => setDialog('add')}
        selectionActions={(ids) => (
          <AddToPlaylist trackIds={pick(ids).map((t) => t.id)} except={p.id}><Button size="sm" variant="ghost"><Plus />Add to…</Button></AddToPlaylist>
        )}
        actions={
          <>
            {p.editable && <Button onPress={() => setDialog('add')}><Plus />Add tracks</Button>}
            {mix && (
              <Button onPress={() => follow.mutate({ id: p.id, follow: !mix.subscribed })} aria-pressed={mix.subscribed}>
                {mix.subscribed ? 'Following' : 'Follow'}
              </Button>
            )}
            <MenuTrigger>
              <Button size="icon" aria-label="More"><Ellipsis /></Button>
              <MenuPopover>
                <Menu onAction={(key) => {
                  if (key === 'queue') player.addToQueue(tracks)
                  if (key === 'rename' || key === 'delete') setDialog(key)
                  if (key === 'refresh') refresh.mutate(p.id, { onSuccess: () => toast({ message: 'Refreshing. It updates in a minute or two.' }) })
                  if (key === 'fork') fork.mutate({ id: p.id }, { onSuccess: (copy) => void navigate({ href: `/playlists/${copy.id}` }), onError: (e) => failed(e, 'copy it') })
                }}>
                  <MenuItem id="queue"><ListPlus />Add to queue</MenuItem>
                  {p.editable && <MenuItem id="rename"><Pencil />Rename</MenuItem>}
                  {!p.editable && <MenuItem id="fork"><CopyPlus />Make an editable copy</MenuItem>}
                  {mix && <MenuItem id="refresh"><RefreshCw />Refresh now</MenuItem>}
                  {p.editable && <><MenuSeparator /><MenuItem id="delete" variant="danger"><Trash2 />Delete</MenuItem></>}
                </Menu>
              </MenuPopover>
            </MenuTrigger>
          </>
        }
      />
      <RenameDialog
        isOpen={dialog === 'rename'}
        onOpenChange={(o) => setDialog(o ? 'rename' : undefined)}
        name={p.name}
        comment={p.comment}
        onSave={async (name, comment) => { await edit.mutateAsync({ id: p.id, revision: p.revision, name, comment }) }}
      />
      <DeleteDialog
        isOpen={dialog === 'delete'}
        onOpenChange={(o) => setDialog(o ? 'delete' : undefined)}
        name={p.name}
        onDelete={() => remove.mutate(p.id, { onSuccess: () => void navigate({ href: '/playlists' }), onError: (e) => failed(e, 'delete it') })}
      />
      <AddTracksDialog
        isOpen={dialog === 'add'}
        onOpenChange={(o) => setDialog(o ? 'add' : undefined)}
        onAdd={async (trackId) => {
          try {
            await edit.mutateAsync({ id: p.id, additions: [trackId] })
          } catch (e) {
            failed(e, 'add that')
            throw e
          }
        }}
      />
    </>
  )
}

