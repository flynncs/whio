import { useState } from 'react'
import { Ellipsis, KeyRound, Plus, RefreshCw, Trash2, TriangleAlert } from 'lucide-react'
import { Badge, StatusDot } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Dialog, DialogBody, DialogFooter, DialogHeader, DialogTitle, Modal } from '@/components/ui/dialog'
import { Empty, EmptyDescription, EmptyIcon, EmptyTitle } from '@/components/ui/empty'
import { Fact, FactLabel, FactValue, Facts } from '@/components/ui/facts'
import { FieldDescription, FieldError, Input, Label } from '@/components/ui/field'
import { Item, ItemActions, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { Menu, MenuItem, MenuPopover, MenuSeparator, MenuTrigger } from '@/components/ui/menu'
import { Page, PageActions, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneAction, PaneContent, PaneLabel } from '@/components/ui/pane'
import { Radio, RadioGroup } from '@/components/ui/radio-group'
import { TextField } from '@/components/ui/text-field'
import { toast } from '@/components/ui/toast'
import { shortDate } from '@/lib/format'
import { ApiError } from '@api/client'
import { copy, useCreateFacadeAccount, useFacadeAccounts, useRevokeFacadeAccount, useRotatePassword, type FacadeAccount, type FacadeKind } from './api'
import { SecretReveal } from './SecretReveal'

const kindLabel: Record<FacadeKind, string> = { subsonic: 'Subsonic', navidrome: 'Navidrome' }

/** what to type into an app's "server" box for each facade. */
function serverAddress(kind: FacadeKind) {
  return kind === 'subsonic' ? window.location.origin : `${window.location.origin}/compat/navidrome`
}

interface Revealed { label: string; username: string; password: string; created: boolean }

export function FacadeAccounts() {
  const accounts = useFacadeAccounts()
  const rotate = useRotatePassword()
  const [creating, setCreating] = useState(false)
  const [revoking, setRevoking] = useState<FacadeAccount | null>(null)
  const [rotating, setRotating] = useState<FacadeAccount | null>(null)
  const [revealed, setRevealed] = useState<Revealed | null>(null)

  const doRotate = async (a: FacadeAccount) => {
    try {
      const { password } = await rotate.mutateAsync(a.id)
      setRevealed({ label: a.label, username: a.username, password, created: false })
      setRotating(null)
    } catch (e) {
      toast({ message: e instanceof ApiError ? e.message : "Couldn't rotate the password", tone: 'bad' })
    }
  }

  return (
    <Page aria-label="Facade accounts">
      <PageHeader>
        <PageHeading>
          <PageTitle>Facade accounts</PageTitle>
          <PageDescription>Logins for Subsonic and Navidrome apps. Give each app its own, so you can revoke one without the rest.</PageDescription>
        </PageHeading>
        <PageActions><Button variant="primary" onPress={() => setCreating(true)}><Plus />New account</Button></PageActions>
      </PageHeader>

      <PageBody>
        {revealed && (
          <Pane tone="accent">
            <PaneLabel>{revealed.label} · {revealed.created ? 'created' : 'new password'}</PaneLabel>
            <PaneAction onPress={() => setRevealed(null)}>done</PaneAction>
            <PaneContent className="touch:px-4 touch:pb-4">
              <SecretReveal username={revealed.username} password={revealed.password}
                onCopy={(what) => copy(what === 'password' ? revealed.password : revealed.username, what, toast)} />
            </PaneContent>
          </Pane>
        )}

        <Pane>
          <PaneLabel>{accounts.data ? `accounts · ${accounts.data.length}` : 'accounts'}</PaneLabel>
          <PaneContent>
            {accounts.isError ? (
              <Empty>
                <EmptyIcon><TriangleAlert /></EmptyIcon>
                <EmptyTitle>Couldn't load your accounts</EmptyTitle>
                <EmptyDescription>The server didn't answer.</EmptyDescription>
                <Button onPress={() => accounts.refetch()}>Try again</Button>
              </Empty>
            ) : accounts.data?.length === 0 ? (
              <Empty>
                <EmptyIcon><KeyRound /></EmptyIcon>
                <EmptyTitle>No facade accounts yet</EmptyTitle>
                <EmptyDescription>Make one for each app you listen in, like Symfonium on your phone or Feishin on your desktop.</EmptyDescription>
                <Button onPress={() => setCreating(true)}>New account</Button>
              </Empty>
            ) : accounts.data?.map((a) => (
              <Item key={a.id} size="status">
                <StatusDot tone="ok" />
                <ItemContent>
                  <ItemTitle>{a.label}</ItemTitle>
                  <ItemDescription>{a.username} · {kindLabel[a.facade].toLowerCase()} · since {shortDate(a.created_at)} {a.migrated && <Badge>migrated</Badge>}</ItemDescription>
                </ItemContent>
                <ItemActions>
                  <MenuTrigger>
                    <Button size="icon" variant="ghost" aria-label={`Actions for ${a.label}`}><Ellipsis /></Button>
                    <MenuPopover>
                      <Menu aria-label={`${a.label} actions`} onAction={(k) => (k === 'rotate' ? setRotating(a) : setRevoking(a))}>
                        <MenuItem id="rotate"><RefreshCw />New password</MenuItem>
                        <MenuSeparator />
                        <MenuItem id="revoke" variant="danger"><Trash2 />Revoke</MenuItem>
                      </Menu>
                    </MenuPopover>
                  </MenuTrigger>
                </ItemActions>
              </Item>
            ))}
          </PaneContent>
        </Pane>

        <Pane>
          <PaneLabel>connecting an app</PaneLabel>
          <PaneContent className="touch:px-4 touch:pb-4">
            <Facts>
              <Fact><FactLabel>subsonic server</FactLabel><FactValue>{serverAddress('subsonic')}</FactValue></Fact>
              <Fact><FactLabel>navidrome server</FactLabel><FactValue>{serverAddress('navidrome')}</FactValue></Fact>
              <Fact><FactLabel>username</FactLabel><FactValue>the account’s username</FactValue></Fact>
              <Fact><FactLabel>password</FactLabel><FactValue>shown once when you create it</FactValue></Fact>
            </Facts>
          </PaneContent>
        </Pane>
      </PageBody>

      <CreateDialog isOpen={creating} onOpenChange={setCreating} onCreated={(a, password) => setRevealed({ label: a.label, username: a.username, password, created: true })} />

      <Modal isOpen={!!rotating} onOpenChange={(o) => !o && setRotating(null)}>
        <Dialog>
          <DialogHeader><DialogTitle>Give {rotating?.label} a new password?</DialogTitle></DialogHeader>
          <DialogBody><p>The old password stops working at once. You'll need to type the new one into the app.</p></DialogBody>
          <DialogFooter>
            <Button variant="ghost" slot="close">Cancel</Button>
            <Button variant="primary" isDisabled={rotate.isPending} onPress={() => rotating && doRotate(rotating)}>New password</Button>
          </DialogFooter>
        </Dialog>
      </Modal>

      <RevokeDialog account={revoking} onClose={() => setRevoking(null)} />
    </Page>
  )
}

function CreateDialog({ isOpen, onOpenChange, onCreated }: { isOpen: boolean; onOpenChange: (o: boolean) => void; onCreated: (a: FacadeAccount, password: string) => void }) {
  const create = useCreateFacadeAccount()
  const [label, setLabel] = useState('')
  const [username, setUsername] = useState('')
  const [facade, setFacade] = useState<FacadeKind>('subsonic')
  const [error, setError] = useState<{ field: 'username' | 'label' | null; message: string } | null>(null)

  const reset = () => { setLabel(''); setUsername(''); setFacade('subsonic'); setError(null) }
  const submit = async () => {
    setError(null)
    try {
      const created = await create.mutateAsync({ facade, username: username.trim(), label: label.trim() || null })
      onCreated(created.account, created.password)
      reset()
      onOpenChange(false)
    } catch (e) {
      const code = e instanceof ApiError ? e.code : ''
      if (code === 'username_taken') setError({ field: 'username', message: `That username is taken on ${kindLabel[facade]}.` })
      else if (code === 'invalid_username') setError({ field: 'username', message: 'Use 1 to 64 letters, digits or . _ - @ +' })
      else if (code === 'invalid_label') setError({ field: 'label', message: 'That name is too long.' })
      else setError({ field: null, message: e instanceof ApiError ? e.message : "Couldn't create the account." })
    }
  }

  return (
    <Modal isOpen={isOpen} onOpenChange={(o) => { if (!o) reset(); onOpenChange(o) }}>
      <Dialog>
        <DialogHeader><DialogTitle>New facade account</DialogTitle></DialogHeader>
        <DialogBody>
          <TextField value={label} onChange={setLabel} isInvalid={error?.field === 'label'}>
            <Label>What it's for</Label>
            <Input placeholder="Symfonium on my phone" />
            <FieldDescription>Shown here so you can tell accounts apart.</FieldDescription>
            <FieldError>{error?.field === 'label' && error.message}</FieldError>
          </TextField>
          <TextField value={username} onChange={setUsername} autoFocus isRequired isInvalid={error?.field === 'username'}>
            <Label>Username</Label>
            <Input className="font-mono" />
            <FieldDescription>The app signs in with this.</FieldDescription>
            <FieldError>{error?.field === 'username' && error.message}</FieldError>
          </TextField>
          <RadioGroup value={facade} onChange={(v) => setFacade(v as FacadeKind)}>
            <Label>App type</Label>
            <Radio value="subsonic">Subsonic, for most apps</Radio>
            <Radio value="navidrome">Navidrome, for apps with a Navidrome mode</Radio>
          </RadioGroup>
          {error?.field === null && <p className="text-small text-love">{error.message}</p>}
        </DialogBody>
        <DialogFooter>
          <Button variant="ghost" slot="close">Cancel</Button>
          <Button variant="primary" isDisabled={!username.trim() || create.isPending} onPress={submit}>Create</Button>
        </DialogFooter>
      </Dialog>
    </Modal>
  )
}

function RevokeDialog({ account, onClose }: { account: FacadeAccount | null; onClose: () => void }) {
  const revoke = useRevokeFacadeAccount()
  const doRevoke = async () => {
    if (!account) return
    try {
      await revoke.mutateAsync(account.id)
      toast({ message: `Revoked ${account.label}` })
      onClose()
    } catch (e) {
      toast({ message: e instanceof ApiError ? e.message : "Couldn't revoke it", tone: 'bad' })
    }
  }
  return (
    <Modal isOpen={!!account} onOpenChange={(o) => !o && onClose()}>
      <Dialog>
        <DialogHeader><DialogTitle>Revoke {account?.label}?</DialogTitle></DialogHeader>
        <DialogBody><p>Apps signed in with this account stop working at once. This can't be undone.</p></DialogBody>
        <DialogFooter>
          <Button variant="ghost" slot="close">Cancel</Button>
          <Button variant="danger" isDisabled={revoke.isPending} onPress={doRevoke}>Revoke</Button>
        </DialogFooter>
      </Dialog>
    </Modal>
  )
}
