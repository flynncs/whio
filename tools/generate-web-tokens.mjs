#!/usr/bin/env node
// generates apps/web/src/styles/tokens.css (css variables) and theme.css (the
// tailwind theme that maps utilities onto them) from design/tokens.json.
//   node tools/generate-web-tokens.mjs          rewrite
//   node tools/generate-web-tokens.mjs --check  fail if stale
import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const src = resolve(root, 'design/tokens.json')
const out = resolve(root, 'apps/web/src/styles/tokens.css')
const themeOut = resolve(root, 'apps/web/src/styles/theme.css')
const t = JSON.parse(readFileSync(src, 'utf8'))

const get = (path) => path.split('.').reduce((o, k) => o[k], t)
const val = (v) => (typeof v === 'string' && v.startsWith('{') ? `var(${cssName(v.slice(1, -1))})` : v)
const names = new Map()
function cssName(path) {
  if (names.has(path)) return names.get(path)
  const desc = get(path).$description ?? ''
  const m = desc.match(/^(--[a-z0-9-]+)/)
  return m ? m[1] : `--${path.replaceAll('.', '-')}`
}
const lines = []
const walk = (node, path) => {
  for (const [k, v] of Object.entries(node)) {
    if (k.startsWith('$')) continue
    const p = path ? `${path}.${k}` : k
    if (v && typeof v === 'object' && '$value' in v) {
      const name = cssName(p)
      names.set(p, name)
      const value = v.$value
      if (v.$type === 'typography') {
        lines.push(`  ${name}: ${value.fontWeight} ${value.fontSize}/${value.lineHeight} ${val(value.fontFamily)};`)
        lines.push(`  ${name}-tracking: ${value.letterSpacing};`)
      } else if (v.$type === 'fontFamily') {
        lines.push(`  ${name}: ${value.map((f) => (f.includes(' ') ? `'${f}'` : f)).join(', ')};`)
      } else {
        lines.push(`  ${name}: ${val(value)};`)
      }
    } else if (v && typeof v === 'object') {
      walk(v, p)
    }
  }
}
walk(t, '')
const css = `/* generated from design/tokens.json by tools/generate-web-tokens.mjs. don't edit. */
:root {
${lines.join('\n')}
  --r: var(--radius-web);
}
`
// tailwind theme. defaults are cleared so only whio's tokens exist as
// colours, fonts and text sizes: bg-s1, text-fg2, border-line, text-cap, font-mono.
// control and row heights read the density variables from base.css, so h-ctl-md
// is 32px on desktop and 44px on touch.
const theme = ['  --color-*: initial;', '  --font-*: initial;', '  --text-*: initial;']
const walkTheme = (node, path) => {
  for (const [k, v] of Object.entries(node)) {
    if (k.startsWith('$')) continue
    const p = path ? `${path}.${k}` : k
    if (v && typeof v === 'object' && '$value' in v) {
      const name = names.get(p)
      if (v.$type === 'color') theme.push(`  --color-${name.slice(2)}: var(${name});`)
      if (v.$type === 'fontFamily') theme.push(`  --font-${k}: ${v.$value.map((f) => (f.includes(' ') ? `'${f}'` : f)).join(', ')};`)
      if (v.$type === 'typography') {
        const x = v.$value
        theme.push(`  --text-${k}: ${x.fontSize};`, `  --text-${k}--line-height: ${x.lineHeight};`, `  --text-${k}--font-weight: ${x.fontWeight};`)
        if (x.letterSpacing && x.letterSpacing !== '0') theme.push(`  --text-${k}--letter-spacing: ${x.letterSpacing};`)
      }
    } else if (v && typeof v === 'object') walkTheme(v, p)
  }
}
walkTheme(t, '')
theme.push(
  '  --spacing-ctl-sm: var(--h-sm);', '  --spacing-ctl-md: var(--h-md);', '  --spacing-ctl-lg: var(--h-lg);',
  '  --spacing-chip: var(--h-chip);', '  --spacing-row: var(--h-row);',
  '  --spacing-row-nav: var(--size-row-nav);', '  --spacing-row-media: var(--size-row-media);', '  --spacing-row-touch: var(--size-row-touch);',
  '  --spacing-sidebar: var(--size-shell-sidebar);', '  --spacing-aside: var(--size-shell-aside);', '  --spacing-status: var(--size-shell-status);', '  --spacing-gutter: var(--size-shell-gutter);',
  '  --radius-ui: var(--r);',
)
const themeCss = `/* generated from design/tokens.json by tools/generate-web-tokens.mjs. don't edit. */
@theme inline {
${theme.join('\n')}
}
`

const files = [[out, css], [themeOut, themeCss]]
if (process.argv[2] === '--check') {
  for (const [file, want] of files) {
    let cur = ''
    try { cur = readFileSync(file, 'utf8') } catch {}
    if (cur !== want) {
      console.error(`${file.slice(root.length + 1)} is out of date. run node tools/generate-web-tokens.mjs`)
      process.exit(1)
    }
  }
  console.log('web tokens are up to date.')
} else {
  for (const [file, want] of files) writeFileSync(file, want)
}
