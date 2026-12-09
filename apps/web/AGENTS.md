# apps/web

rules for any agent (or person) changing the web app. the design spec is
[`design/README.md`](../../design/README.md); values live in
[`design/tokens.json`](../../design/tokens.json); screen references are in
[`design/boards/`](../../design/boards/index.html).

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

- `src/ui/` primitives (react aria + tokens) and composites.
- `src/features/<name>/` one folder per feature, public api through `index.ts`
  only. no imports between features.
- `src/api/schema.d.ts` is generated from the openapi contract
  (`tools/generate-web-api-contract.sh`). don't edit it by hand.

## done means

- stories for new or changed `src/ui` components, desktop and touch density.
- a screen story with mock data at 1440×900 and 390×844 for new screens.
- keyboard path works, icon-only buttons have labels, status isn't colour-only.
- type check, lint and story build pass.
