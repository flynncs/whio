#!/usr/bin/env node
// generates apps/web/src/ui/tokens.css from design/tokens.json.
//   node tools/generate-web-tokens.mjs          rewrite
//   node tools/generate-web-tokens.mjs --check  fail if stale
import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const src = resolve(root, 'design/tokens.json')
const out = resolve(root, 'apps/web/src/ui/tokens.css')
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
if (process.argv[2] === '--check') {
  let cur = ''
  try { cur = readFileSync(out, 'utf8') } catch {}
  if (cur !== css) {
    console.error('apps/web/src/ui/tokens.css is out of date. run node tools/generate-web-tokens.mjs')
    process.exit(1)
  }
  console.log('web tokens are up to date.')
} else {
  writeFileSync(out, css)
}
