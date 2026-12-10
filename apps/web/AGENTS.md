# apps/web

rules for any agent (or person) changing the web app. the design spec is
[`design/README.md`](../../design/README.md); values live in
[`design/tokens.json`](../../design/tokens.json); screen references are in
[`design/boards/`](../../design/boards/index.html).

## storybook is the source of truth

the live storybook is at https://flynncs.github.io/whio/ (rebuilt on every push
to main). run it locally with `npm run storybook` in this folder.

- **Foundations** tokens, type, icons, the control height rule.
- **Primitives / Composites** every component, with a docs page that says when
  to use it and what not to do, and stories for every variant at desktop and
  touch density.
- **Screens** full screens with mock data at 1440×900 and 390×844. copy their
  composition when building the real feature.

before building any ui, read the docs page of each component you'll use.

## build ui only from `src/ui`

- import components from `src/ui`. don't write raw markup for something the
  library already has (buttons, fields, rows, panes, menus, dialogs).
- missing a component, variant or icon? add it to `src/ui` first, with stories for
  every variant and state, then use it. never define a one-off inside a feature.
- no hex colours, px sizes, radii or shadows in feature code. use tokens or
  component props. `tokens.css` is generated from `design/tokens.json`; edit the
  json, not the css.
- one row of controls = one height (sm 26 · md 32 · touch 44). badges never sit
  among controls; filters are chips.

## structure

- `src/ui/` primitives (react aria + tokens) and composites. import via `@ui`.
- `src/app/` app wiring: router (`router.tsx`), session gate and sign-in,
  layout, nav. features plug their routes in here.
- `src/stories/` storybook: foundations, component stories, screen stories.
- `src/mocks/` fixture data for stories only.
- `src/features/<name>/` one folder per feature, public api through `index.ts`
  only. no imports between features.
- `src/api/schema.d.ts` is generated from the openapi contract
  (`tools/generate-web-api-contract.sh`). don't edit it by hand. call the api
  through `api` + `unwrap` from `@api/client` inside tanstack query hooks; a
  route the contract lacks gets added to the contract first, never hand-typed.

## done means

- stories for new or changed `src/ui` components, desktop and touch density.
- a screen story with mock data at 1440×900 and 390×844 for new screens.
- keyboard path works, icon-only buttons have labels, status isn't colour-only.
- `npm run typecheck`, `npm run lint` and `npm run build-storybook` pass (ci runs
  them, plus the token drift check).
- lint enforces the feature rules: no hex, px, inline styles or raw controls in
  `src/features`, no imports of `@ui` internals or react aria, no cross-feature
  imports.
