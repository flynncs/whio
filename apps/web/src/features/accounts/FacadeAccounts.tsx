import { useState } from 'react'
import {
  Badge, Button, Dialog, EmptyState, Facts, IconButton, Menu, MenuItem, MenuSeparator, Page, PageHeader, Pane, Radio, RadioGroup,
  SecretReveal, StatusRow, TextField, shortDate, toast,
} from '@ui'
import { ApiError } from '@api/client'
import { copy, useCreateFacadeAccount, useFacadeAccounts, useRevokeFacadeAccount, useRotatePassword, type FacadeAccount, type FacadeKind } from './api'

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

  const header = (
    <PageHeader
      title="Facade accounts"
      description="Logins for Subsonic and Navidrome apps. Give each app its own, so you can revoke one without the rest."
      actions={<Button variant="primary" icon="plus" onPress={() => setCreating(true)}>New account</Button>}
    />
  )

  return (
    <Page label="Facade accounts" header={header}>
      {revealed && (
        <Pane label={`${revealed.label} · ${revealed.created ? 'created' : 'new password'}`} tone="accent" action={{ label: 'done', onPress: () => setRevealed(null) }}>
          <SecretReveal username={revealed.username} secret={revealed.password}
            onCopy={(what) => copy(what === 'secret' ? revealed.password : revealed.username, what === 'secret' ? 'password' : 'username', toast)} />
        </Pane>
      )}

      <Pane label={accounts.data ? `accounts · ${accounts.data.length}` : 'accounts'}>
        {accounts.isError ? (
          <EmptyState icon="warn" title="Couldn't load your accounts" body="The server didn't answer." action={<Button onPress={() => accounts.refetch()}>Try again</Button>} />
        ) : accounts.data?.length === 0 ? (
          <EmptyState icon="key" title="No facade accounts yet" body="Make one for each app you listen in, like Symfonium on your phone or Feishin on your desktop." action={<Button onPress={() => setCreating(true)}>New account</Button>} />
        ) : accounts.data?.map((a) => (
          <StatusRow key={a.id} tone="ok" title={a.label}
            detail={<>{a.username} · {kindLabel[a.facade].toLowerCase()} · since {shortDate(a.created_at)} {a.migrated && <Badge>migrated</Badge>}</>}
            action={
              <Menu label={`${a.label} actions`} trigger={<IconButton icon="more" label={`Actions for ${a.label}`} />}
                onAction={(k) => (k === 'rotate' ? setRotating(a) : setRevoking(a))}>
                <MenuItem id="rotate" icon="refresh">New password</MenuItem>
                <MenuSeparator />
                <MenuItem id="revoke" icon="trash" tone="danger">Revoke</MenuItem>
              </Menu>
            } />
        ))}
      </Pane>

      <Pane label="connecting an app">
        <Facts items={[
          ['subsonic server', serverAddress('subsonic')],
          ['navidrome server', serverAddress('navidrome')],
          ['username', 'the account’s username'],
          ['password', 'shown once when you create it'],
        ]} />
      </Pane>

      <CreateDialog isOpen={creating} onOpenChange={setCreating} onCreated={(a, password) => setRevealed({ label: a.label, username: a.username, password, created: true })} />

      <Dialog title={`Give ${rotating?.label ?? ''} a new password?`} isOpen={!!rotating} onOpenChange={(o) => !o && setRotating(null)}
        actions={(close) => <><Button variant="ghost" onPress={close}>Cancel</Button><Button variant="primary" isDisabled={rotate.isPending} onPress={() => rotating && doRotate(rotating)}>New password</Button></>}>
        <p className="w-small">The old password stops working at once. You'll need to type the new one into the app.</p>
      </Dialog>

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
  const submit = async (close: () => void) => {
    setError(null)
    try {
      const created = await create.mutateAsync({ facade, username: username.trim(), label: label.trim() || null })
      onCreated(created.account, created.password)
      reset()
      close()
    } catch (e) {
      const code = e instanceof ApiError ? e.code : ''
      if (code === 'username_taken') setError({ field: 'username', message: `That username is taken on ${kindLabel[facade]}.` })
      else if (code === 'invalid_username') setError({ field: 'username', message: 'Use 1 to 64 letters, digits or . _ - @ +' })
      else if (code === 'invalid_label') setError({ field: 'label', message: 'That name is too long.' })
      else setError({ field: null, message: e instanceof ApiError ? e.message : "Couldn't create the account." })
    }
  }

  return (
    <Dialog title="New facade account" isOpen={isOpen} onOpenChange={(o) => { if (!o) reset(); onOpenChange(o) }}
      actions={(close) => <><Button variant="ghost" onPress={close}>Cancel</Button><Button variant="primary" isDisabled={!username.trim() || create.isPending} onPress={() => submit(close)}>Create</Button></>}>
      <TextField label="What it's for" placeholder="Symfonium on my phone" hint="Shown here so you can tell accounts apart." value={label} onChange={setLabel}
        error={error?.field === 'label' ? error.message : undefined} />
      <TextField label="Username" mono value={username} onChange={setUsername} autoFocus hint="The app signs in with this." isRequired
        error={error?.field === 'username' ? error.message : undefined} />
      <RadioGroup label="App type" value={facade} onChange={(v) => setFacade(v as FacadeKind)}>
        <Radio value="subsonic">Subsonic, for most apps</Radio>
        <Radio value="navidrome">Navidrome, for apps with a Navidrome mode</Radio>
      </RadioGroup>
      {error?.field === null && <p className="w-small w-error-text">{error.message}</p>}
    </Dialog>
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
    <Dialog title={`Revoke ${account?.label ?? ''}?`} isOpen={!!account} onOpenChange={(o) => !o && onClose()}
      actions={(close) => <><Button variant="ghost" onPress={close}>Cancel</Button><Button variant="danger" isDisabled={revoke.isPending} onPress={doRevoke}>Revoke</Button></>}>
      <p className="w-small">Apps signed in with this account stop working at once. This can't be undone.</p>
    </Dialog>
  )
}
