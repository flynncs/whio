import { useState } from 'react'
import { TriangleAlert } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Empty, EmptyDescription, EmptyIcon, EmptyTitle } from '@/components/ui/empty'
import { Fact, FactLabel, FactValue, Facts } from '@/components/ui/facts'
import { FieldDescription, FieldError, Input, Label, TextArea } from '@/components/ui/field'
import { NumberField, NumberFieldInput } from '@/components/ui/number-field'
import { FormStack, Page, PageActions, PageBody, PageDescription, PageHeader, PageHeading, PageTitle } from '@/components/ui/page'
import { Pane, PaneContent, PaneLabel } from '@/components/ui/pane'
import { Slider, SliderMarks, SliderTrack } from '@/components/ui/slider'
import { TextField } from '@/components/ui/text-field'
import { toast } from '@/components/ui/toast'
import { relativeTime } from '@/lib/format'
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

  const bad = (field: string) => (badField === field ? fieldMessage[field] : undefined)

  return (
    <Page aria-label="Settings">
      <PageHeader>
        <PageHeading>
          <PageTitle>Settings</PageTitle>
          <PageDescription>How whio builds your mixes and playlists.</PageDescription>
        </PageHeading>
        <PageActions>
          <Button variant="ghost" isDisabled={!dirty} onPress={() => setDraft(null)}>Discard</Button>
          <Button variant="primary" isDisabled={!dirty || save.isPending} onPress={submit}>Save</Button>
        </PageActions>
      </PageHeader>
      <PageBody>
        <Pane>
          <PaneLabel>{prefs.data?.updated_at ? `mixes · saved ${relativeTime(prefs.data.updated_at)}` : 'mixes'}</PaneLabel>
          <PaneContent className="touch:px-4 touch:pb-4">
            {prefs.isError ? (
              <Empty>
                <EmptyIcon><TriangleAlert /></EmptyIcon>
                <EmptyTitle>Couldn't load your settings</EmptyTitle>
                <EmptyDescription>The server didn't answer.</EmptyDescription>
                <Button onPress={() => prefs.refetch()}>Try again</Button>
              </Empty>
            ) : value && (
              <FormStack>
                <Slider value={Math.round(value.discovery_ratio * 100)} onChange={(v) => set('discovery_ratio', v / 100)}>
                  <Label>Discovery</Label>
                  <SliderTrack />
                  <SliderMarks><span>what you know</span><span>{Math.round(value.discovery_ratio * 100)}% new</span><span>all new</span></SliderMarks>
                </Slider>
                <Slider value={Math.round(value.obscurity_level * 100)} onChange={(v) => set('obscurity_level', v / 100)}>
                  <Label>Obscurity</Label>
                  <SliderTrack />
                  <SliderMarks><span>well known</span><span>deep cuts</span></SliderMarks>
                </Slider>
                <NumberField minValue={15} maxValue={100} value={value.default_playlist_size} onChange={(v) => set('default_playlist_size', v)} isInvalid={!!bad('default_playlist_size')}>
                  <Label>Playlist size</Label>
                  <NumberFieldInput unit="tracks" />
                  <FieldError>{bad('default_playlist_size')}</FieldError>
                </NumberField>
                <NumberField minValue={0} maxValue={8} value={value.rotating_mix_slots} onChange={(v) => set('rotating_mix_slots', v)} isInvalid={!!bad('rotating_mix_slots')}>
                  <Label>Rotating mixes</Label>
                  <NumberFieldInput />
                  <FieldDescription>Daily mixes kept fresh for you.</FieldDescription>
                  <FieldError>{bad('rotating_mix_slots')}</FieldError>
                </NumberField>
                <TextField maxLength={2} value={value.region} onChange={(v) => set('region', v.toUpperCase())} isInvalid={!!bad('region')}>
                  <Label>Region</Label>
                  <Input className="w-20 font-mono" />
                  <FieldDescription>Two-letter country code, for charts and editorial playlists.</FieldDescription>
                  <FieldError>{bad('region')}</FieldError>
                </TextField>
                <TextField value={value.taste_notes ?? ''} onChange={(v) => set('taste_notes', v)} isInvalid={!!bad('taste_notes')}>
                  <Label>Taste notes</Label>
                  <TextArea rows={4} placeholder="More 70s soul, less stadium rock. No Christmas music." />
                  <FieldDescription>Read by the mix builder. Up to 1,000 characters.</FieldDescription>
                  <FieldError>{bad('taste_notes')}</FieldError>
                </TextField>
              </FormStack>
            )}
          </PaneContent>
        </Pane>
        <Pane>
          <PaneLabel>account</PaneLabel>
          <PaneContent className="touch:px-4 touch:pb-4">
            <Facts>
              <Fact><FactLabel>username</FactLabel><FactValue>{me.username}</FactValue></Fact>
              <Fact><FactLabel>name</FactLabel><FactValue>{me.display_name || '—'}</FactValue></Fact>
              <Fact><FactLabel>role</FactLabel><FactValue>{me.role}</FactValue></Fact>
            </Facts>
          </PaneContent>
        </Pane>
      </PageBody>
    </Page>
  )
}

function strip(p: CurationPreferences | Draft | undefined): Draft | undefined {
  if (!p) return undefined
  const { default_playlist_size, discovery_ratio, obscurity_level, region, rotating_mix_slots, taste_notes } = p
  return { default_playlist_size, discovery_ratio, obscurity_level, region, rotating_mix_slots, taste_notes: taste_notes ?? null }
}
