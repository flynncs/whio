import type { Meta, StoryObj } from '@storybook/react-vite'
import { Button, Icon, iconNames, AlbumTheme, Artwork } from '../ui'
import { blue, cover, moss, rose } from '../mocks/data'
import { Spec, Stack } from './kit'

const meta = { title: 'Foundations' } satisfies Meta
export default meta
type Story = StoryObj<typeof meta>

const swatch = (v: string, name: string) => (
  <div key={v} style={{ width: 132 }}>
    <div style={{ height: 44, background: `var(${v})`, border: '1px solid var(--line)' }} />
    <div className="w-small" style={{ color: 'var(--fg)', marginTop: 6 }}>{name}</div>
    <div className="w-cap">{v}</div>
  </div>
)

export const Colour: Story = {
  render: () => (
    <Stack>
      <Spec title="surfaces" note="five steps of slate. depth comes from these and hairlines, never shadows (menus and dialogs are the exception).">
        {[['--bg0', 'well'], ['--bg', 'base'], ['--s1', 'raised'], ['--s2', 'hover'], ['--s3', 'active']].map(([v, n]) => swatch(v, n))}
      </Spec>
      <Spec title="text" note="labels and metadata are --fg3 in mono. body is --fg. --fg0 is for titles and the current item.">
        {[['--fg0', 'strong'], ['--fg', 'body'], ['--fg1', 'secondary'], ['--fg2', 'muted'], ['--fg3', 'label']].map(([v, n]) => swatch(v, n))}
      </Spec>
      <Spec title="lines and signal" note="duck blue is focus, selection and nav. love red is hearts and destructive actions only.">
        {[['--line', 'hairline'], ['--line2', 'control'], ['--brand', 'duck blue'], ['--love', 'love / danger'], ['--ok', 'ok'], ['--warn', 'warning']].map(([v, n]) => swatch(v, n))}
      </Spec>
    </Stack>
  ),
}

export const AlbumThemes: Story = {
  render: () => (
    <Spec title="album theme · --acc --wash" note="pulled from the cover: hue kept, lightness fixed at L .80 (accent) and L .20 (wash). applies to the album header, player and playing row only.">
      {[['blue', blue, 2], ['moss', moss, 3], ['rose', rose, 6]].map(([n, t, c]) => (
        <AlbumTheme key={n as string} theme={t as typeof blue}>
          <div style={{ width: 360, border: '1px solid var(--line)', background: 'linear-gradient(180deg, var(--wash), var(--bg))', padding: 12, display: 'flex', gap: 12, alignItems: 'center' }}>
            <Artwork src={cover(c as number)} size={48} />
            <div style={{ flex: 1 }}><div className="w-cap" style={{ color: 'var(--acc)' }}>{n as string} · {(t as typeof blue).accent}</div><div className="w-cap">wash {(t as typeof blue).wash}</div></div>
            <Button size="sm" variant="primary" icon="play">Play</Button>
          </div>
        </AlbumTheme>
      ))}
    </Spec>
  ),
}

export const Type: Story = {
  render: () => (
    <Stack gap={0}>
      {([
        ['h1', <h1 className="w-h1">Mossbank</h1>, 'sans 600 · 40/44'],
        ['h2', <h2 className="w-h2">Facade accounts</h2>, 'sans 600 · 24/30'],
        ['h3', <h3 className="w-h3">Up next</h3>, 'sans 600 · 16/22'],
        ['body', <span style={{ color: 'var(--fg)' }}>Nine songs about moss, fences and the long way home.</span>, 'sans 400 · 14/20'],
        ['small', <span className="w-small">Pōkeka · Mossbank</span>, 'sans 400 · 13/18'],
        ['num', <span className="w-num" style={{ color: 'var(--fg1)' }}>03:58 · 214 · 24/96</span>, 'mono 400 · 12/18 · tabular'],
        ['cap', <span className="w-cap">library / albums · you've played</span>, 'mono 400 · 11/16 · lowercase'],
      ] as const).map(([k, el, spec]) => (
        <div key={k} style={{ display: 'grid', gridTemplateColumns: '64px 1fr 240px', gap: 16, alignItems: 'baseline', padding: '10px 0', borderBottom: '1px solid var(--s2)' }}>
          <span className="w-cap">{k}</span>{el}<span className="w-cap" style={{ textAlign: 'right' }}>{spec}</span>
        </div>
      ))}
      <p className="w-small" style={{ color: 'var(--fg2)' }}>sans for anything you read, mono for anything you scan.</p>
    </Stack>
  ),
}

export const Spacing: Story = {
  render: () => (
    <Spec title="4px base" note="rows: nav 32, table 36, media 44, touch 56. pane padding 16–20, gutter 12.">
      {[4, 8, 12, 16, 20, 28, 40].map((v) => (
        <div key={v} style={{ display: 'flex', flexDirection: 'column', gap: 6, alignItems: 'flex-start', justifyContent: 'flex-end', height: 60 }}>
          <span style={{ width: v, height: v, background: 'color-mix(in oklab, var(--brand) 30%, transparent)', border: '1px solid var(--brand)' }} />
          <span className="w-cap">{v}</span>
        </div>
      ))}
    </Spec>
  ),
}

export const Icons: Story = {
  render: () => (
    <Spec title="16px · 1.4 stroke · square caps" note="one set. transport and heart are filled. need a new one? add it to src/ui/icon.tsx first.">
      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(10, 96px)', gap: 4 }}>
        {iconNames.map((n) => (
          <div key={n} style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 6, padding: '10px 0', color: 'var(--fg)' }}>
            <Icon name={n} /><span className="w-cap" style={{ fontSize: 10 }}>{n}</span>
          </div>
        ))}
      </div>
    </Spec>
  ),
}
