import { useState, type ReactNode } from 'react'
import { ListMusic, Plus } from 'lucide-react'
import { ApiError } from '@api/client'
import { Button } from '@/components/ui/button'
import { Dialog, DialogBody, DialogFooter, DialogHeader, DialogTitle, Modal } from '@/components/ui/dialog'
import { Input, Label, FieldError } from '@/components/ui/field'
import { Menu, MenuItem, MenuPopover, MenuSeparator, MenuTrigger } from '@/components/ui/menu'
import { TextField } from '@/components/ui/text-field'
import { toast } from '@/components/ui/toast'
import { useMe } from '@app/session'
import { useCreatePlaylist, useEditPlaylist, usePlaylists } from './api'

/**
 * "add to…": a menu of your playlists, and a new one. wrap the button that opens it.
 *
 * <AddToPlaylist trackIds={ids}><Button><Plus />Add to…</Button></AddToPlaylist>
 */
export function AddToPlaylist({ trackIds, except, onAdded, children }: { trackIds: string[]; except?: string; onAdded?: () => void; children: ReactNode }) {
  const playlists = usePlaylists()
  const edit = useEditPlaylist()
  const [creating, setCreating] = useState(false)
  const me = useMe().id
  // only your own playlists take tracks
  const mine = (playlists.data?.items ?? []).filter((p) => p.owner.id === me && p.id !== except)
  const add = async (id: string, name: string) => {
    try {
      await edit.mutateAsync({ id, additions: trackIds })
      toast({ message: `Added ${trackIds.length === 1 ? 'a track' : `${trackIds.length} tracks`} to ${name}` })
      onAdded?.()
    } catch (e) {
      toast({ message: e instanceof ApiError && e.status === 403 ? `${name} isn't yours to change.` : `Couldn't add to ${name}.`, tone: 'bad' })
    }
  }
  return (
    <>
      <MenuTrigger>
        {children}
        <MenuPopover>
          <Menu onAction={(key) => (key === '__new' ? setCreating(true) : void add(String(key), mine.find((p) => p.id === key)?.name ?? 'the playlist'))}>
            {mine.map((p) => <MenuItem key={p.id} id={p.id}><ListMusic />{p.name}</MenuItem>)}
            {mine.length > 0 && <MenuSeparator />}
            <MenuItem id="__new"><Plus />New playlist…</MenuItem>
          </Menu>
        </MenuPopover>
      </MenuTrigger>
      <NewPlaylistDialog isOpen={creating} onOpenChange={setCreating} trackIds={trackIds} onCreated={onAdded} />
    </>
  )
}

/** name a new playlist, optionally starting it with some tracks. */
export function NewPlaylistDialog({ isOpen, onOpenChange, trackIds = [], onCreated }: {
  isOpen: boolean
  onOpenChange: (open: boolean) => void
  trackIds?: string[]
  onCreated?: (id: string) => void
}) {
  const create = useCreatePlaylist()
  const edit = useEditPlaylist()
  const [name, setName] = useState('')
  const [error, setError] = useState<string>()
  const close = () => { setName(''); setError(undefined); onOpenChange(false) }
  const submit = async () => {
    try {
      const made = await create.mutateAsync({ name: name.trim() })
      if (trackIds.length) await edit.mutateAsync({ id: made.id, revision: made.revision, additions: trackIds })
      toast({ message: `Made ${made.name}` })
      onCreated?.(made.id)
      close()
    } catch (e) {
      setError(e instanceof ApiError && e.status === 400 ? 'Use a name of 1 to 255 characters.' : "Couldn't make the playlist.")
    }
  }
  return (
    <Modal isOpen={isOpen} onOpenChange={(o) => (o ? onOpenChange(o) : close())}>
      <Dialog>
        <DialogHeader><DialogTitle>New playlist</DialogTitle></DialogHeader>
        <DialogBody>
          <TextField value={name} onChange={setName} autoFocus isRequired isInvalid={!!error} onKeyDown={(e) => e.key === 'Enter' && name.trim() && void submit()}>
            <Label>Name</Label>
            <Input placeholder="Late drives" />
            <FieldError>{error}</FieldError>
          </TextField>
          {trackIds.length > 0 && <p className="text-small text-fg2">Starts with {trackIds.length === 1 ? 'the track' : `${trackIds.length} tracks`} you picked.</p>}
        </DialogBody>
        <DialogFooter>
          <Button variant="ghost" slot="close">Cancel</Button>
          <Button variant="primary" isDisabled={!name.trim() || create.isPending} onPress={submit}>Create</Button>
        </DialogFooter>
      </Dialog>
    </Modal>
  )
}
