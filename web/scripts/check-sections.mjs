// The hard rule, web side (the Rust side is build.rs): a section's files may
// import only from their own folder, from src/shared, and from packages this
// app declares in package.json. So no
// section can reach another's code, and none grows a dependency on another
// daemon by accident (goodlux, 2026-11-06). Run before every build.
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, resolve, relative, dirname } from 'node:path'

const src = resolve(import.meta.dirname, '../src')
const shared = join(src, 'shared')
const bad = []
const pkg = JSON.parse(readFileSync(resolve(import.meta.dirname, '../package.json'), 'utf8'))
const declared = new Set(Object.keys({ ...pkg.dependencies, ...pkg.devDependencies }))
const packageOf = (spec) => (spec.startsWith('@') ? spec.split('/').slice(0, 2).join('/') : spec.split('/')[0])

function walk(dir) {
  for (const n of readdirSync(dir)) {
    const p = join(dir, n)
    if (statSync(p).isDirectory()) walk(p)
    else if (/\.(ts|svelte)$/.test(n)) check(p)
  }
}

function check(file) {
  const home = join(src, 'sections', relative(join(src, 'sections'), file).split('/')[0])
  const text = readFileSync(file, 'utf8')
  for (const m of text.matchAll(/(?:import|export)[^'"]*?from\s+['"]([^'"]+)['"]|import\s*\(\s*['"]([^'"]+)['"]/g)) {
    const spec = m[1] ?? m[2]
    if (!spec.startsWith('.')) {
      if (declared.has(packageOf(spec))) continue
      bad.push(`${relative(src, file)}: imports '${spec}', which package.json does not declare`)
      continue
    }
    const to = resolve(dirname(file), spec)
    if (!(to.startsWith(home + '/') || to.startsWith(shared + '/') || to === shared)) {
      bad.push(`${relative(src, file)}: imports '${spec}' from outside its section`)
    }
  }
}

walk(join(src, 'sections'))
if (bad.length) {
  console.error('A section reaches outside its own folder (only src/shared and declared packages are allowed):')
  for (const b of bad) console.error('  ' + b)
  process.exit(1)
}
console.log('sections: each imports only itself and shared')
