# design

whio ui: terminal, dialled back. hairline panes, mono labels, album-tinted
player, duck blue for everything else.

| file | what |
| --- | --- |
| `tokens.json` | colours, type, spacing, sizes, radii. w3c design tokens format. the only place values live |
| `boards/` | static snapshots of every screen, desktop + mobile. open `boards/index.html`. reference, not spec |
| `../apps/web/src/components/ui/` | the component library: composable parts on react aria + tailwind. every component has storybook stories |
| [storybook](https://flynncs.github.io/whio/) | the live library: component docs, every variant, full screens desktop + phone. `npm run storybook` in `apps/web` |
| `../apps/web/AGENTS.md` | rules for any agent touching the web app |

when a board and the storybook disagree, the storybook wins. when the storybook
and this file disagree, fix one of them.

## principles

1. **grounded, not decorative.** structure comes from 1px hairlines and labels,
   not shadows, gradients or rounded cards. the only gradient is the album wash.
2. **sans to read, mono to scan.** titles, names and sentences are ibm plex sans.
   numbers, times, formats, paths, labels and keys are ibm plex mono, lowercase.
3. **panes, not cards.** each area is a pane: a hairline box with a mono label
   sitting on its top line. panes nest at most one level.
4. **the music sets the colour.** duck blue `#74a7e8` is focus, selection and
   nav. the playing album tints the player, the album header and the playing
   row, nothing else.
5. **quiet density.** admin screens can be dense. one primary action per view,
   everything else default or ghost.
6. **keyboard first.** every action has a shortcut. the status bar shows the few
   that matter on that screen.

## tokens

`tokens.json` generates `apps/web/src/styles/tokens.css` (css variables) and
`theme.css`, the tailwind v4 `@theme` that turns them into classes (`bg-s1`,
`text-fg2`, `border-line`, `text-cap`, `h-ctl-md`, `rounded-ui`). tailwind's own
colours and type sizes are switched off. components never use raw hex, px or
radius values.

| group | css variables |
| --- | --- |
| surfaces | `--bg0` well · `--bg` base · `--s1` raised · `--s2` hover · `--s3` active |
| lines | `--line` hairline · `--line2` control border |
| text | `--fg0` strong · `--fg` body · `--fg1` secondary · `--fg2` muted · `--fg3` label |
| signal | `--brand` · `--love` hearts and destructive · `--ok` · `--warn` |
| album | `--acc` · `--wash` (per album, see below) |
| shape | `--r`: 0 on web, 10px in the macos build |

- **type:** h1 40/44 600 · h2 24/30 600 · h3 16/22 600 · body 14/20 · small
  13/18 · num mono 12/18 tabular · cap mono 11/16.
- **spacing:** 4px base: 4, 8, 12, 16, 20, 28, 40. gutter 12, pane padding 16–20.
- **rows:** nav 32 · table 36 · media 44 · touch 56.
- **icons:** [lucide](https://lucide.dev), 16px in controls. transport and heart
  are filled (`fill-current`). icons go into components as children.

### control heights

everything in one row shares one height.

| size | px | where |
| --- | --- | --- |
| sm | 26 | table cells, dense bars, selection bar, chips |
| md | 32 | page toolbars, inputs, page header actions |
| lg | 40 | rare: empty states, onboarding |
| touch | 44 | every control on a phone. chips are 32 |

badges (18px) label things inline with text. they're never clickable and never
sit in a row of controls. filters you pick from are chips.

## album theming

1. on ingest, take the cover's dominant colour and convert it to oklch.
2. keep the hue. accent = L 0.80 C 0.08, wash = L 0.20 C 0.025, gamut-mapped by
   dropping chroma.
3. store both on the album row. the client never computes them.
4. apply to the album header, now playing and the playing row only. nav, focus
   and selection stay duck blue.
5. cover chroma under 0.02 falls back to brand blue.

lightness is fixed, so contrast is the same for every album.

## components

all ui comes from `apps/web/src/components/ui`, written the shadcn way: one file
per component, each exporting small parts you compose, styled with tailwind
classes from the theme. behaviour and accessibility come from react aria
components. every part takes `className` (merged with `cn()`) and carries a
`data-slot`. variants use `tv()` from `@/lib/utils`.

```tsx
<Pane>
  <PaneLabel>recently added</PaneLabel>
  <PaneAction>see all</PaneAction>
  <PaneContent>
    <Item>
      <ItemMedia><Artwork src={cover} /></ItemMedia>
      <ItemContent><ItemTitle>Kererū</ItemTitle><ItemDescription>Pōkeka</ItemDescription></ItemContent>
    </Item>
  </PaneContent>
</Pane>
```

**controls:** Button (primary, default, ghost, danger · sm, md, lg, icon-sm,
icon, icon-lg), field parts (Label, Input, TextArea, InputGroup, FieldDescription,
FieldError) inside TextField / SearchField / NumberField, Select, Menu, Checkbox,
Switch, RadioGroup, Tabs (page and pane line), Chip, Badge, Status, Kbd,
Progress, Slider, Tooltip, Dialog (a bottom sheet on touch), Toast, Link.

**layout and data:** Page (header, title, actions, body), Columns, FormStack,
Pane, Item, List, Table, Card, Hero, Facts, Stats, SelectionBar, ActionBar, Log,
Empty, StatusBar, Splash.

**player:** AlbumTheme, NowPlaying, Transport, MiniPlayer, Lyrics.

**shell:** Shell, ShellAside, Sidebar and its group/item parts, MobileShell,
MobileHeader, MobileBody, MobileDock, TabBar.

**blocks** in `src/components/` compose those parts for things that look the
same everywhere, like TrackTable (a Table on desktop, a List on touch).

**track row states:** default · hover (play and ⋯ appear) · playing (album
accent) · selected (brand, shift/⌘ multi-select) · unavailable (40%, reason in
mono).

## rules

for people and agents alike.

- don't invent components inside a feature. missing a part or variant? add it to
  `src/components/ui` with stories first, then use it.
- no raw colours, sizes or radii in feature code. theme classes only.
- features live in `src/features/<name>/` and export through `index.ts` only.
  lint blocks cross-feature imports and direct react aria imports.
- every component has stories covering each variant and state, at desktop and
  touch density.
- every screen has a story with mock data at 1440×900 and 390×844.
- icon-only buttons have an aria-label and a tooltip with the shortcut.
- status is a dot plus a word, never colour alone.
- destructive actions use the danger button and either confirm or offer undo.
- management pages open with a PageHeader: h2, one line of context, md actions on
  the right, primary last.
- secrets (facade passwords) show once in SecretReveal, then never again.

## screens

**listener:** home, library, album, search, playlist (view, edit, add tracks),
queue, history, live lyrics, facade accounts, sessions, settings.

**admin** (role-gated, same shell, extra nav group): overview, users and roles,
downloads, connectors, logs.

**shell:** sidebar 240 · main pane · optional right pane 340–380 · status bar 28.
screens without the right pane show the MiniPlayer in the sidebar.

## live lyrics

- synced lines from lrclib or embedded lrc. "synced" badge when timing exists.
- current line is `--fg0` and larger, sung words take the album accent, past
  lines fade, upcoming lines are `--fg2`.
- scroll to look ahead, snaps back after 3s. click a line to seek.
- `[` `]` nudge timing (saved per track). `t` toggles translation.
- desktop: full player and a now playing tab. mobile: its own screen.

## mobile

no separate mobile library. primitives are shared; composites take
`density="touch"` (or read the breakpoint) and switch layout. every function
stays available on a phone; only where it lives changes.

| part | desktop | phone |
| --- | --- | --- |
| shell | sidebar, main, right pane, status bar | tabs (home, library, search, you), stack, mini player above tabs |
| pane | hairline box, label on the line | full-bleed section, top hairline, label on the line |
| right pane | details, add tracks, now playing | bottom sheet or full-screen push |
| TrackTable | columns | MediaRow, extra columns fold into line two |
| hover actions | play and ⋯ on hover | ⋯ always visible, long-press opens the same menu |
| ContextMenu | floating menu | action sheet with an item header |
| SelectionBar | bar above the table | bottom action bar |
| Dialog | centred 420 | bottom sheet, full-width primary |
| keyboard hints | status bar | dropped |

admin lives under the you tab on phones.

## macos (tauri)

- native vibrancy behind a floating translucent sidebar, traffic lights inset.
- content stays solid `--bg`; panes and hairlines unchanged.
- `--r` is 10px, toolbar controls become glass capsules.
- it's a theme, not a fork. real liquid glass is drawn by macos; the webview
  approximates it with vibrancy and backdrop blur.
