# apps/web

rules for any agent (or person) changing the web app. the design spec is
[`design/README.md`](../../design/README.md); values live in
[`design/tokens.json`](../../design/tokens.json); screen references are in
[`design/boards/`](../../design/boards/index.html).

## storybook is the source of truth

the live storybook is at https://flynncs.github.io/whio/ (rebuilt on every push
to main). run it locally with `npm run storybook` in this folder.

- **Foundations** tokens, type, the control height rule.
- **Components** every part, with a docs page that shows how to compose it, when
  to use it and what not to do, and stories for every variant at desktop and
  touch density.
- **Blocks** compositions used across screens, like the track table.
- **Screens** full screens with mock data at 1440×900 and 390×844. copy their
  composition when building the real feature.

before building any ui, read the docs page of each component you'll use.

## build ui from `src/components/ui`

components are shadcn-style: one kebab-case file per component in
`src/components/ui`, each exporting small parts that you compose. they sit on
react aria components and are styled with tailwind v4 classes from whio's theme.

```tsx
<MenuTrigger>
  <Button size="icon" variant="ghost" aria-label="More"><Ellipsis /></Button>
  <MenuPopover>
    <Menu>
      <MenuItem id="rotate"><RefreshCw />New password</MenuItem>
      <MenuSeparator />
      <MenuItem id="revoke" variant="danger"><Trash2 />Revoke</MenuItem>
    </Menu>
  </MenuPopover>
</MenuTrigger>
```

- compose parts; don't add config props. a part takes `className` (merged with
  `cn()` from `@/lib/utils`), sets `data-slot`, and gets variants from `tv()`.
  parents style children through `data-slot` and `group-*` selectors, not props.
- icons are [lucide](https://lucide.dev) components passed as children.
- missing a part or variant? add it in `src/components/ui` first, with stories
  for every variant and state, then use it. never define a one-off in a feature.
- use theme classes only: `bg-s1`, `text-fg2`, `border-line`, `text-cap`,
  `h-ctl-md`, `rounded-ui`, `touch:` for phones. tailwind's default colours and
  type sizes are off. `src/styles/tokens.css` and `theme.css` are generated from
  `design/tokens.json`; edit the json.
- one row of controls = one height (sm 26 · md 32 · touch 44). badges never sit
  among controls; filters are chips.
- blocks that compose parts the same way everywhere (the track table) live in
  `src/components/`.

## structure

- `src/components/ui/` the parts. import each from its file:
  `@/components/ui/button`.
- `src/components/` blocks built from the parts: the track table, tiles and
  short lists (`tiles.tsx`).
- `src/lib/` `cn` and `tv`, density (`useDensity`, `DensityProvider`), formatting.
- `src/styles.css` the one stylesheet: tailwind, the theme, the touch and macos
  variants. don't add component css.
- `src/app/` app wiring: router (`router.tsx`), session gate and sign-in,
  layout, nav. features plug their routes in here.
- `src/stories/` storybook: foundations, component stories, screen stories.
- `src/player/` the audio player: one engine per tab (hls through hls.js, the
  queue, playback reports, the saved queue). read it with `usePlayer`, act with
  `player.*`. any feature can use it; its ui lives in `src/features/player`.
- `src/playlists/` playlist queries and the "add to…" menu, for any feature
  that lists tracks. the playlist screens live in `src/features/playlists`.
- `src/api/media.ts` artwork, stream and hls urls, and api tracks to `TrackView`.
- `src/mocks/` fixture data for stories only.
- `src/features/<name>/` one folder per feature, public api through `index.ts`
  only. no imports between features. a screen is a `FooView` that takes view
  models (stories render it with mocks) and a `Foo` that loads data into it.
- `src/api/schema.d.ts` is generated from the openapi contract
  (`tools/generate-web-api-contract.sh`). don't edit it by hand. call the api
  through `api` + `unwrap` from `@api/client` inside tanstack query hooks; a
  route the contract lacks gets added to the contract first, never hand-typed.

## done means

- stories for new or changed components, desktop and touch density.
- a screen story with mock data at 1440×900 and 390×844 for new screens.
- keyboard path works, icon-only buttons have labels, status isn't colour-only.
- `npm run typecheck`, `npm run lint` and `npm run build-storybook` pass (ci runs
  them, plus the token drift check).
- lint enforces the feature rules: no hex, px, arbitrary colours, inline styles
  or raw controls in `src/features` and `src/app`, no direct react aria imports,
  no cross-feature imports.
