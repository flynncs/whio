import { useState } from 'react'
import { Button, EmptyState, Facts, FormStack, NumberField, Page, PageHeader, Pane, Slider, TextField, relativeTime, toast } from '@ui'
import { ApiError } from '@api/client'
import { usePreferences, useSavePreferences, type CurationPreferences } from './api'
import { useMe } from '@app/session'

type Draft = Omit<CurationPreferences, 'updated_at'>

const fieldMessage: Record<string, string> = {
  region: 'Use a two-letter country code, like NZ.',
  default_playlist_size: 'Pick between 15 and 100 tracks.',
  rotating_mix_slots: 'Pick up to 8 mixes.',
  taste_notes: 'Keep notes under 1,000 characters.',
}

export function Settings() {
  const me = useMe()
  const prefs = usePreferences()
  const save = useSavePreferences()
  const [draft, setDraft] = useState<Draft | null>(null)
  const [badField, setBadField] = useState<string | null>(null)
  const value: Draft | undefined = draft ?? prefs.data
  const dirty = !!draft && JSON.stringify(draft) !== JSON.stringify(strip(prefs.data))
  const set = <K extends keyof Draft>(k: K, v: Draft[K]) => value && setDraft({ ...strip(value)!, [k]: v })

  const submit = async () => {
    if (!draft) return
    setBadField(null)
    try {
      await save.mutateAsync({ ...draft, region: draft.region.trim().toUpperCase(), taste_notes: draft.taste_notes?.trim() || null })
      setDraft(null)
      toast({ message: 'Saved' })
    } catch (e) {
      const field = e instanceof ApiError ? Object.keys(fieldMessage).find((f) => e.message.includes(f)) : undefined
      setBadField(field ?? null)
      toast({ message: field ? fieldMessage[field] : e instanceof ApiError ? e.message : "Couldn't save", tone: 'bad' })
    }
  }

  const header = (
    <PageHeader title="Settings" description="How whio builds your mixes and playlists."
      actions={<>
        <Button variant="ghost" isDisabled={!dirty} onPress={() => setDraft(null)}>Discard</Button>
        <Button variant="primary" isDisabled={!dirty || save.isPending} onPress={submit}>Save</Button>
      </>} />
  )

  return (
    <Page label="Settings" header={header}>
      <Pane label={prefs.data?.updated_at ? `mixes · saved ${relativeTime(prefs.data.updated_at)}` : 'mixes'}>
        {prefs.isError ? (
          <EmptyState icon="warn" title="Couldn't load your settings" body="The server didn't answer." action={<Button onPress={() => prefs.refetch()}>Try again</Button>} />
        ) : value && (
          <FormStack>
            <Slider showLabel label="Discovery" value={Math.round(value.discovery_ratio * 100)} onChange={(v) => set('discovery_ratio', v / 100)}
              start="what you know" middle={`${Math.round(value.discovery_ratio * 100)}% new`} end="all new" />
            <Slider showLabel label="Obscurity" value={Math.round(value.obscurity_level * 100)} onChange={(v) => set('obscurity_level', v / 100)}
              start="well known" end="deep cuts" />
            <NumberField label="Playlist size" unit="tracks" minValue={15} maxValue={100} value={value.default_playlist_size}
              onChange={(v) => set('default_playlist_size', v)} error={badField === 'default_playlist_size' ? fieldMessage.default_playlist_size : undefined} />
            <NumberField label="Rotating mixes" hint="Daily mixes kept fresh for you." minValue={0} maxValue={8} value={value.rotating_mix_slots}
              onChange={(v) => set('rotating_mix_slots', v)} error={badField === 'rotating_mix_slots' ? fieldMessage.rotating_mix_slots : undefined} />
            <TextField label="Region" mono hint="Two-letter country code, for charts and editorial playlists." maxLength={2} value={value.region}
              onChange={(v) => set('region', v.toUpperCase())} error={badField === 'region' ? fieldMessage.region : undefined} />
            <TextField label="Taste notes" rows={4} placeholder="More 70s soul, less stadium rock. No Christmas music." hint="Read by the mix builder. Up to 1,000 characters."
              value={value.taste_notes ?? ''} onChange={(v) => set('taste_notes', v)} error={badField === 'taste_notes' ? fieldMessage.taste_notes : undefined} />
          </FormStack>
        )}
      </Pane>
      <Pane label="account">
        <Facts items={[['username', me.username], ['name', me.display_name || '—'], ['role', me.role]]} />
      </Pane>
    </Page>
  )
}

function strip(p: CurationPreferences | Draft | undefined): Draft | undefined {
  if (!p) return undefined
  const { default_playlist_size, discovery_ratio, obscurity_level, region, rotating_mix_slots, taste_notes } = p
  return { default_playlist_size, discovery_ratio, obscurity_level, region, rotating_mix_slots, taste_notes: taste_notes ?? null }
}
