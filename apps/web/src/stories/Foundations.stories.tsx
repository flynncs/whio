import type { Meta, StoryObj } from '@storybook/react-vite'
import { Play } from 'lucide-react'
import { Artwork } from '@/components/ui/artwork'
import { Button } from '@/components/ui/button'
import { AlbumTheme } from '@/components/ui/player'
import { blue, cover, moss, rose } from '../mocks/data'
import { Spec, Stack } from './kit'

const meta = {
  title: 'Foundations',
  parameters: {
    docs: {
      description: {
        component: `
the tokens live in \`design/tokens.json\` and become tailwind's theme: \`bg-s1\`, \`text-fg2\`, \`border-line\`, \`text-cap\`, \`h-ctl-md\`, \`rounded-ui\`.
tailwind's default colours and type sizes are switched off, so only these exist.`,
      },
    },
  },
} satisfies Meta
export default meta
type Story = StoryObj<typeof meta>

const swatch = (cls: string, name: string, token: string) => (
  <div key={token} className="w-33">
    <div className={`h-11 border border-line ${cls}`} />
    <div className="mt-1.5 text-small text-fg">{name}</div>
    <div className="font-mono text-cap text-fg3">{token}</div>
  </div>
)

export const Colour: Story = {
  render: () => (
    <Stack>
      <Spec title="surfaces" note="five steps of slate. depth comes from these and hairlines, never shadows (menus and dialogs are the exception).">
        {swatch('bg-bg0', 'well', 'bg0')}{swatch('bg-bg', 'base', 'bg')}{swatch('bg-s1', 'raised', 's1')}{swatch('bg-s2', 'hover', 's2')}{swatch('bg-s3', 'active', 's3')}
      </Spec>
      <Spec title="text" note="labels and metadata are fg3 in mono. body is fg. fg0 is for titles and the current item.">
        {swatch('bg-fg0', 'strong', 'fg0')}{swatch('bg-fg', 'body', 'fg')}{swatch('bg-fg1', 'secondary', 'fg1')}{swatch('bg-fg2', 'muted', 'fg2')}{swatch('bg-fg3', 'label', 'fg3')}
      </Spec>
      <Spec title="lines and signal" note="duck blue (brand) is focus, selection and nav. love red is hearts and destructive actions only.">
        {swatch('bg-line', 'hairline', 'line')}{swatch('bg-line2', 'control', 'line2')}{swatch('bg-brand', 'duck blue', 'brand')}
        {swatch('bg-love', 'love / danger', 'love')}{swatch('bg-ok', 'ok', 'ok')}{swatch('bg-warn', 'warning', 'warn')}
      </Spec>
    </Stack>
  ),
}

export const AlbumThemes: Story = {
  render: () => (
    <Spec title="album theme · acc · wash" note="pulled from the cover: hue kept, lightness fixed at L .80 (accent) and L .20 (wash). applies to the album header, player and playing row only.">
      {([['blue', blue, 2], ['moss', moss, 3], ['rose', rose, 6]] as const).map(([n, t, c]) => (
        <AlbumTheme key={n} accent={t.accent} wash={t.wash}>
          <div className="flex w-90 items-center gap-3 border border-line bg-linear-to-b from-wash to-bg p-3">
            <Artwork src={cover(c)} size={48} />
            <div className="flex-1 font-mono text-cap text-fg3"><div className="text-acc">{n} · {t.accent}</div><div>wash {t.wash}</div></div>
            <Button size="sm" variant="primary"><Play className="fill-current" />Play</Button>
          </div>
        </AlbumTheme>
      ))}
    </Spec>
  ),
}

export const Type: Story = {
  render: () => (
    <Stack className="gap-0">
      {([
        ['h1', <h1 className="text-h1 text-fg0">Mossbank</h1>, 'sans 600 · 40/44'],
        ['h2', <h2 className="text-h2 text-fg0">Facade accounts</h2>, 'sans 600 · 24/30'],
        ['h3', <h3 className="text-h3 text-fg0">Up next</h3>, 'sans 600 · 16/22'],
        ['body', <span className="text-fg">Nine songs about moss, fences and the long way home.</span>, 'sans 400 · 14/20'],
        ['small', <span className="text-small">Pōkeka · Mossbank</span>, 'sans 400 · 13/18'],
        ['num', <span className="font-mono text-num text-fg1 tabular-nums">03:58 · 214 · 24/96</span>, 'mono 400 · 12/18 · tabular'],
        ['cap', <span className="font-mono text-cap text-fg3">library / albums · you've played</span>, 'mono 400 · 11/16 · lowercase'],
      ] as const).map(([k, el, spec]) => (
        <div key={k} className="grid grid-cols-[64px_1fr_240px] items-baseline gap-4 border-b border-s2 py-2.5">
          <span className="font-mono text-cap text-fg3">text-{k}</span>{el}<span className="text-right font-mono text-cap text-fg3">{spec}</span>
        </div>
      ))}
      <p className="pt-3 text-small text-fg2">sans for anything you read, mono for anything you scan.</p>
    </Stack>
  ),
}

export const Spacing: Story = {
  render: () => (
    <Spec title="4px base" note="rows: nav 32 (h-row-nav), table 36 (h-row), media 44 (min-h-row-media), touch 56. pane padding 16–20, gutter 12.">
      {[1, 2, 3, 4, 5, 7, 10].map((v) => (
        <div key={v} className="flex h-15 flex-col items-start justify-end gap-1.5">
          <span className="border border-brand bg-brand/30" style={{ width: v * 4, height: v * 4 }} />
          <span className="font-mono text-cap text-fg3">{v} · {v * 4}px</span>
        </div>
      ))}
    </Spec>
  ),
}
