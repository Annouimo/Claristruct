import { test, expect, type Page, type APIRequestContext } from '@playwright/test'
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { once } from 'node:events'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync, rmSync, symlinkSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join, resolve, extname } from 'node:path'
import { createInterface } from 'node:readline'
import type { Action, Entry, Snapshot } from '../src/reader'

const A = '190207d2233d368e546e29a8efe38755bfe1aefd'
const B = '706ed1b2d616d074146ad3e925bb39bdb7388a3b'
const project = process.env.PIC_PROJECT
const evidence = process.env.CLARISTRUCT_EVIDENCE
const assetArgs = process.env.CLARISTRUCT_EMBEDDED ? [] : ['--assets', resolve('dist')]
const binary = process.env.CLARISTRUCT_BIN ?? resolve('../target/debug/claristruct')
const git = (cwd: string, ...args: string[]) => execFileSync('git', args, { cwd, encoding: 'utf8' }).trim()
const record = '.claristruct-reading.json'

async function server(path: string, ref: string, port = '0', readOnly = false) {
  const args = ['server', '--project', path, '--ref', ref, '--port', port, ...assetArgs]
  if (readOnly) args.push('--read-only')
  const process = spawn(binary, args)
  const address = await new Promise<string>((accept, reject) => {
    process.stderr.on('data', data => reject(new Error(String(data))))
    process.on('error', reject)
    process.on('exit', code => reject(new Error('Server exited with code ' + code)))
    createInterface({ input: process.stdout }).on('line', line => {
      if (line.startsWith('http://')) accept(line)
    })
  })
  return { process, address }
}

async function stop(process: ChildProcess) {
  if (process.exitCode !== null || process.signalCode !== null) return
  process.kill()
  await once(process, 'exit')
}

const file = (page: Page, name: string) => page.getByRole('main').getByRole('button', { name, exact: true })
const panel = (page: Page) => page.getByRole('complementary', { name: 'Reading panel' })
const snapshot = async (request: APIRequestContext, address: string): Promise<Snapshot> =>
  (await request.get(address + 'api/snapshot.json')).json()
const endpoint = (address: string, data: Snapshot) => address + 'api/session/' + data.token + '/'
const send = (request: APIRequestContext, address: string, data: Snapshot, action: Action) =>
  request.post(endpoint(address, data) + 'action', { data: action, headers: { origin: new URL(address).origin } })

function entry(data: Snapshot, path: string): Entry {
  const item = data.entries.find(entry => entry.path === path)
  if (!item) throw new Error('Missing entry ' + path)
  return item
}

async function capture(page: Page, name: string, fullPage = false) {
  if (evidence) await page.screenshot({ path: join(evidence, name + '.png'), fullPage })
}

async function compareBlobs(page: Page, address: string, commit: string, suffixes: string[]) {
  const data = await snapshot(page.request, address)
  for (const suffix of suffixes) {
    const path = 'projects/1d-pic/' + suffix
    const id = entry(data, path).id
    const response = await page.request.get(endpoint(address, data) + 'target/blob/' + id + '/content.bin')
    expect(response.ok()).toBe(true)
    expect(await response.body()).toEqual(execFileSync('git', ['show', commit + ':' + path], { cwd: project }))
  }
}

async function enterPic(page: Page) {
  await page.getByRole('button', { name: 'Enter projects/1d-pic', exact: true }).click()
  await expect(page.getByRole('heading', { name: '1d-pic', exact: true })).toBeVisible()
  await page.getByRole('button', { name: 'Enter src/pic1d', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'pic1d', exact: true })).toBeVisible()
}

function commit(path: string, message: string) {
  git(path, 'add', '--all')
  git(path, '-c', 'user.name=Test', '-c', 'user.email=test@example.com', 'commit', '-qm', message)
  return git(path, 'rev-parse', 'HEAD')
}

test('PIC B exposes five modules and actual source before any file selection', async ({ page }) => {
  test.skip(!project, 'Set PIC_PROJECT to run real PIC coverage')
  const app = await server(project!, B, '0', true)
  try {
    await page.goto(app.address)
    await expect(page.getByRole('button', { name: 'Target 706ed1b' })).toBeVisible()
    await enterPic(page)
    const main = page.getByRole('main')
    for (const pkg of ['application', 'domain', 'kernels', 'recording', 'analysis']) {
      await expect(main.getByRole('button', { name: 'Enter ' + pkg, exact: true })).toBeVisible()
    }
    for (const object of ['Simulation', 'Particles', 'drift', 'Recorder', 'Result']) {
      await expect(main.getByRole('button', { name: new RegExp('^(class|function) ' + object + '$') })).toBeVisible()
    }
    await expect(main.locator('.short-source').filter({ hasText: 'x += v[:, 0] * dt' })).toBeVisible()
    await expect(main.getByRole('button', { name: /def __getitem__/ })).toBeVisible()
    await expect(main.getByRole('button', { name: /def advance\(self, dt: float\)/ })).toBeVisible()
    await expect(main.getByRole('button', { name: /def step\(self\)/ })).toBeVisible()
    await expect(main.getByRole('button', { name: /def record\(self, time, x, v, weights\)/ })).toBeVisible()
    await expect(panel(page)).toHaveCount(0)
    await capture(page, '01-pic-knowledge')

    await main.getByRole('button', { name: /def advance\(self, dt: float\)/ }).click()
    await expect(panel(page).getByRole('region', { name: 'Source code' })).toContainText('drift(self.x, self.v, dt)')
    await expect(panel(page).getByText('repository candidate')).toBeVisible()
    await expect(main.locator('[data-file$="kernels/drift.py"]')).toHaveClass(/linked/)
    await capture(page, '02-pic-advance')
    await panel(page).getByRole('button', { name: /drift\.py · drift/ }).click()
    await expect(panel(page).getByRole('heading', { name: 'drift', exact: true })).toBeVisible()
    await expect(panel(page).getByRole('region', { name: 'Source code' })).toHaveCount(0)
    await panel(page).getByRole('button', { name: 'Full original', exact: true }).click()
    await expect(panel(page).getByRole('region', { name: 'Source code' })).toContainText('import numpy as np')
    await page.getByRole('navigation').getByRole('button', { name: '1d-pic', exact: true }).click()
    await expect(panel(page).getByRole('heading', { name: 'drift', exact: true })).toBeVisible()
    await file(page, 'DESIGN.md').click()
    await expect(panel(page).getByRole('heading', { name: '1D PIC 设计备忘' })).toBeVisible()
    await capture(page, '03-pic-design')
    await panel(page).getByRole('link', { name: 'ARCHITECTURE.md' }).first().click()
    await expect(panel(page).getByRole('heading', { name: 'ARCHITECTURE.md' })).toBeVisible()

    await page.getByRole('button', { name: 'Enter src/pic1d', exact: true }).click()
    await main.getByRole('button', { name: 'class Particles', exact: true }).click()
    await expect(main.locator('[data-file$="kernels/drift.py"]')).toHaveClass(/linked/)
    await panel(page).getByRole('button', { name: 'Clear focus' }).click()
    await expect(main.locator('.linked')).toHaveCount(0)
    await expect(panel(page)).toHaveCount(0)
    await page.setViewportSize({ width: 390, height: 844 })
    await expect(main.getByRole('button', { name: 'class Particles', exact: true })).toBeVisible()
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390)
    await capture(page, '04-pic-narrow', true)
    await compareBlobs(page, app.address, B, [
      'DESIGN.md', 'src/pic1d/domain/particles.py', 'src/pic1d/kernels/drift.py',
      'src/pic1d/application/simulation.py', 'src/pic1d/analysis/result.py',
    ])
  } finally {
    await stop(app.process)
  }
})

test('isolated PIC A review advances, opens B and compares old and current knowledge in place', async ({ page, request }) => {
  test.skip(!project, 'Set PIC_PROJECT to run real PIC coverage')
  const dir = mkdtempSync(join(tmpdir(), 'claristruct-pic-review-'))
  const path = join(dir, 'pic')
  let app: Awaited<ReturnType<typeof server>> | undefined
  try {
    git(dir, 'clone', '--no-checkout', '--shared', project!, path)
    app = await server(path, A)
    page.on('dialog', dialog => dialog.accept())
    await page.goto(app.address)
    await page.getByRole('button', { name: 'Reading', exact: true }).click()
    await expect(page.getByText('First reading')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Advance baseline' })).toBeDisabled()
    const original = await snapshot(request, app.address)
    expect((await send(request, app.address, original, { action: 'advance' })).status()).toBe(409)
    await enterPic(page)
    const main = page.getByRole('main')
    await expect(main.locator('.short-source').filter({ hasText: 'return x + v[:, 0] * dt' })).toBeVisible()
    await expect(main.getByRole('button', { name: 'class Result', exact: true })).toHaveCount(0)
    await compareBlobs(page, app.address, A, ['src/pic1d/kernels/drift.py', 'src/pic1d/analysis/result.py'])
    await main.getByRole('button', { name: 'function drift', exact: true }).click()
    await panel(page).getByRole('button', { name: 'Confirm definition' }).click()
    await expect(panel(page).getByRole('button', { name: 'Definition confirmed' })).toBeDisabled()
    await expect(page.getByRole('button', { name: 'Advance baseline' })).toBeDisabled()
    const drift = entry(original, 'projects/1d-pic/src/pic1d/kernels/drift.py')
    const partial = await snapshot(request, app.address)
    expect(partial.reading?.pending).toContain(drift.id)
    expect(partial.reading?.parts[drift.id]).toHaveLength(1)
    await capture(page, '05-first-reading-partial')

    await page.reload()
    expect((await snapshot(request, app.address)).reading?.parts[drift.id]).toEqual(partial.reading?.parts[drift.id])
    await page.getByRole('button', { name: 'Reading', exact: true }).click()
    await page.getByRole('button', { name: 'Confirm whole scope' }).click()
    await expect(page.getByRole('button', { name: 'Advance baseline' })).toBeEnabled()
    await capture(page, '06-first-reading-ready')
    await page.getByRole('button', { name: 'Advance baseline' }).click()
    await expect(page.getByText('Baseline saved.')).toBeVisible()
    expect(JSON.parse(readFileSync(join(path, record), 'utf8')).commit).toBe(A)
    await page.getByRole('textbox', { name: 'Commit or ref' }).fill(B)
    await page.getByRole('button', { name: 'Open', exact: true }).click()
    await expect(page.getByRole('button', { name: 'Target 706ed1b' })).toBeVisible()
    await enterPic(page)
    const current = await snapshot(request, app.address)
    expect(current.base?.commit).toBe(A)
    expect(current.reading?.pending).toContain(entry(current, drift.path).id)
    expect(current.reading?.pending).not.toContain(entry(current, 'projects/1d-pic/src/pic1d/domain/__init__.py').id)
    await expect(main.getByRole('button', { name: 'class Result', exact: true })).toBeVisible()
    await file(page, 'result.py').click()
    await panel(page).getByRole('button', { name: 'Changes' }).click()
    await expect(panel(page).getByText('Added · class Result', { exact: true })).toBeVisible()
    await expect(panel(page).getByText('Interface changed · function load_result', { exact: true })).toBeVisible()
    await expect(panel(page).locator('.patch')).toContainText('+class Result:')
    await capture(page, '07-pic-result-delta')
    await file(page, 'drift.py').click()
    await panel(page).getByRole('button', { name: 'Changes' }).click()
    await expect(panel(page).locator('.patch')).toContainText('+    x += v[:, 0] * dt')
    await expect(panel(page).locator('.patch')).toContainText('-    return x + v[:, 0] * dt')
    await capture(page, '08-pic-drift-delta')
    await panel(page).getByRole('button', { name: 'Before original' }).click()
    await panel(page).getByRole('button', { name: 'Full original', exact: true }).click()
    await expect(panel(page).getByRole('region', { name: 'Source code' })).toContainText('return x + v[:, 0] * dt')
    await page.getByRole('button', { name: 'Before 190207d', exact: true }).click()
    await expect(main.getByRole('button', { name: 'class Result', exact: true })).toHaveCount(0)
    await expect(main.locator('.short-source').filter({ hasText: 'return x + v[:, 0] * dt' })).toBeVisible()

    await page.getByRole('button', { name: 'Target 706ed1b', exact: true }).click()
    await page.getByRole('navigation').getByRole('button', { name: current.project, exact: true }).click()
    await page.getByRole('button', { name: 'Confirm whole scope' }).click()
    await page.getByRole('button', { name: 'Advance baseline' }).click()
    await expect(page.getByText('Baseline saved.')).toBeVisible()
    expect(JSON.parse(readFileSync(join(path, record), 'utf8')).commit).toBe(B)
    await capture(page, '10-baseline-saved')
    expect((await snapshot(request, app.address)).changes.length).toBeGreaterThan(0)
  } finally {
    if (app) await stop(app.process)
    rmSync(dir, { recursive: true, force: true })
  }
})

test('rules, exact moves, deletions, rename ambiguity, unchanged confirmation and record-only commits', async ({ request }) => {
  const path = mkdtempSync(join(tmpdir(), 'claristruct-review-fixture-'))
  let app: Awaited<ReturnType<typeof server>> | undefined
  try {
    git(path, 'init', '-q')
    for (const [name, text] of Object.entries({
      '.readignore': 'enter.txt\n.readignore\n', 'enter.txt': 'enter', 'leave.txt': 'leave',
      'removed.txt': 'removed', 'rename.txt': 'unique', 'untouched.txt': 'untouched', 'changed.txt': 'old',
    })) writeFileSync(join(path, name), text)
    writeFileSync(join(path, 'first-duplicate.txt'), 'duplicate content')
    writeFileSync(join(path, 'second-duplicate.txt'), 'duplicate content')
    mkdirSync(join(path, 'hidden'))
    writeFileSync(join(path, 'hidden', '.readignore'), '!child.txt\n')
    writeFileSync(join(path, 'hidden', 'child.txt'), 'ignored by the directory rule')
    writeFileSync(join(path, '.readignore'), 'enter.txt\n.readignore\n/hidden/\n')
    const old = commit(path, 'A')
    app = await server(path, old)
    const first = await snapshot(request, app.address)
    expect(first.reading?.pending).toContain(entry(first, '.readignore').id)
    expect(first.reading?.pending).not.toContain(entry(first, 'enter.txt').id)
    expect(first.reading?.pending).toContain(entry(first, 'hidden/.readignore').id)
    expect(first.reading?.pending).not.toContain(entry(first, 'hidden/child.txt').id)
    const touched = entry(first, 'changed.txt').id
    const unchanged = entry(first, 'untouched.txt').id
    expect((await send(request, app.address, first, { action: 'confirm', file: touched })).ok()).toBe(true)
    expect((await send(request, app.address, first, { action: 'confirm', file: unchanged })).ok()).toBe(true)
    writeFileSync(join(path, 'changed.txt'), 'new')
    const next = commit(path, 'B')
    const temporary = await (await send(request, app.address, first, { action: 'open', reference: next })).json() as Snapshot
    expect(temporary.reading?.pending).not.toContain(entry(temporary, 'untouched.txt').id)
    expect(temporary.reading?.pending).toContain(entry(temporary, 'changed.txt').id)
    expect((await send(request, app.address, first, { action: 'confirm', file: touched })).status()).toBe(409)
    expect((await request.get(endpoint(app.address, first) + 'target/blob/' + touched + '/content.bin')).status()).toBe(409)

    const back = await (await send(request, app.address, temporary, { action: 'open', reference: old })).json() as Snapshot
    expect((await send(request, app.address, back, { action: 'confirm_scope', directory: null })).ok()).toBe(true)
    expect((await send(request, app.address, back, { action: 'advance' })).ok()).toBe(true)

    git(path, 'mv', 'rename.txt', 'moved.txt')
    git(path, 'rm', 'removed.txt')
    git(path, 'mv', 'first-duplicate.txt', 'other-duplicate.txt')
    writeFileSync(join(path, '.readignore'), 'leave.txt\n.readignore\n/hidden/\n')
    const final = commit(path, 'Scope and structure change')
    const changed = await (await send(request, app.address, back, { action: 'open', reference: final })).json() as Snapshot
    expect(changed.reading?.pending).toContain(entry(changed, 'enter.txt').id)
    expect(changed.reading?.pending).not.toContain(entry(changed, 'leave.txt').id)
    expect(changed.changes.map(([, change]) => change.kind)).toEqual(expect.arrayContaining(['moved', 'deleted', 'included', 'excluded']))
    expect(changed.changes.some(([, change]) => change.new === entry(changed, record).id)).toBe(false)
    expect(changed.changes.find(([, change]) => change.new === entry(changed, 'other-duplicate.txt').id)?.[1].kind).toBe('added')
    expect((await send(request, app.address, changed, { action: 'confirm_scope', directory: null })).ok()).toBe(true)
    expect((await send(request, app.address, changed, { action: 'advance' })).status()).toBe(409)
    for (const id of changed.reading!.events) {
      expect((await send(request, app.address, changed, { action: 'confirm_event', change: id })).ok()).toBe(true)
    }
    expect((await send(request, app.address, changed, { action: 'advance' })).ok()).toBe(true)
    const persisted = commit(path, 'Record reading baseline')
    const clean = await (await send(request, app.address, changed, { action: 'open', reference: persisted })).json() as Snapshot
    expect(clean.reading?.pending).toEqual([])
    expect(clean.changes).toEqual([])

    writeFileSync(join(path, record), JSON.stringify({ format: 1, commit: 'f'.repeat(40) }))
    const unavailable = await (await send(request, app.address, clean, { action: 'open', reference: persisted })).json() as Snapshot
    expect(unavailable.baseline_error).toContain('Cannot read baseline')
    expect(unavailable.reading?.writable).toBe(false)
    expect((await send(request, app.address, unavailable, { action: 'advance' })).status()).toBe(409)
  } finally {
    if (app) await stop(app.process)
    rmSync(path, { recursive: true, force: true })
  }
})

test('inert repository content, request origin, stale download and symlink-safe reading writes', async ({ page, request }) => {
  const dir = mkdtempSync(join(tmpdir(), 'claristruct-security-'))
  const path = join(dir, 'repo')
  mkdirSync(path)
  let app: Awaited<ReturnType<typeof server>> | undefined
  try {
    git(path, 'init', '-q')
    writeFileSync(join(path, 'design.md'), '# Safe text\n\n<script>window.injected = 1</script>\n\n![remote](https://example.invalid/a.png)\n\n[committed](./%E7%B2%92%20%23.txt)\n\n[missing](../../outside.txt)\n\n[x](javascript:alert(1))\n\n$E=mc^2$')
    writeFileSync(join(path, '粒 #.txt'), 'committed text\r\n')
    writeFileSync(join(path, 'unsafe.html'), '<script>window.injected = 1</script>')
    writeFileSync(join(path, 'broken.py'), 'def broken(\n')
    writeFileSync(join(path, 'blob.bin'), Buffer.from([0, 255]))
    writeFileSync(join(dir, 'outside.txt'), 'outside')
    if (process.platform !== 'win32') symlinkSync(join(dir, 'outside.txt'), join(path, 'link'))
    const old = commit(path, 'Old')
    writeFileSync(join(path, '粒 #.txt'), 'new committed')
    const next = commit(path, 'New')
    writeFileSync(join(path, '粒 #.txt'), 'staged')
    git(path, 'add', '--', '粒 #.txt')
    writeFileSync(join(path, '粒 #.txt'), 'worktree')
    app = await server(path, old)
    const outside: string[] = []
    page.on('request', item => {
      if (!item.url().startsWith(app!.address)) outside.push(item.url())
    })
    await page.goto(app.address)
    await file(page, 'design.md').click()
    await expect(panel(page).getByRole('heading', { name: 'Safe text' })).toBeVisible()
    await expect(page.locator('.prose script, .prose img, .prose a[href^="javascript:"]')).toHaveCount(0)
    await expect(panel(page).locator('math')).toHaveCount(1)
    expect(outside).toEqual([])
    await expect(page.getByRole('link', { name: 'missing' })).toHaveAttribute('aria-disabled', 'true')
    await page.getByRole('link', { name: 'committed' }).click()
    await expect(panel(page).getByRole('region', { name: 'Source code' })).toContainText('committed text')
    await file(page, 'broken.py').click()
    await expect(panel(page).getByText('Partial Python syntax', { exact: false })).toBeVisible()
    await panel(page).getByRole('button', { name: 'Full original', exact: true }).click()
    await expect(panel(page).getByRole('region', { name: 'Source code' })).toContainText('def broken(')
    await file(page, 'blob.bin').click()
    await expect(panel(page).getByText('Binary or non-UTF-8 original.', { exact: false })).toBeVisible()
    if (process.platform !== 'win32') {
      await file(page, 'link').click()
      await expect(panel(page).getByText('Git symlink target text')).toBeVisible()
      await expect(panel(page).getByRole('region', { name: 'Source code' })).toContainText('/outside.txt')
    }
    const data = await snapshot(request, app.address)
    const resources = endpoint(app.address, data)
    const original = resources + 'target/blob/' + entry(data, 'unsafe.html').id + '/content.bin'
    const html = await request.get(original)
    expect(html.headers()['content-type']).toContain('text/plain')
    expect(html.headers()['x-content-type-options']).toBe('nosniff')
    expect(await html.text()).toBe('<script>window.injected = 1</script>')
    expect((await request.get(resources + 'target/blob/99999/content.bin')).status()).toBe(404)
    expect((await request.get(resources + 'target/blob/%2Fetc%2Fpasswd/content.bin')).status()).toBe(400)
    expect((await request.get(app.address + 'api/snapshot.json', { headers: { Host: 'example.invalid' } })).status()).toBe(403)
    expect((await request.post(resources + 'action', { data: { action: 'advance' }, headers: { origin: 'https://example.invalid' } })).status()).toBe(403)
    expect((await request.post(resources + 'action', { data: { action: 'advance' } })).status()).toBe(403)
    expect((await send(request, app.address, data, { action: 'confirm_scope', directory: null })).ok()).toBe(true)
    if (process.platform !== 'win32') {
      symlinkSync(join(dir, 'outside.txt'), join(path, record))
      expect((await send(request, app.address, data, { action: 'advance' })).status()).toBe(409)
      expect(readFileSync(join(dir, 'outside.txt'), 'utf8')).toBe('outside')
    }
    const port = new URL(app.address).port
    await stop(app.process)
    app = await server(path, next, port)
    expect((await request.get(original)).status()).toBe(409)
    expect((await request.get(resources + 'target/structure/0/index.json')).status()).toBe(409)
    expect((await request.get(resources + 'diff/0/patch.json')).status()).toBe(409)
    expect((await send(request, app.address, data, { action: 'confirm_scope', directory: null })).status()).toBe(409)
  } finally {
    if (app) await stop(app.process)
    rmSync(dir, { recursive: true, force: true })
  }
})

test('static publication serves scoped PIC comparison at a subpath without reading APIs or private state', async ({ page }) => {
  test.skip(!project, 'Set PIC_PROJECT to run real PIC coverage')
  const dir = mkdtempSync(join(tmpdir(), 'claristruct-publication-'))
  const path = join(dir, 'pic')
  const out = join(dir, 'publication')
  const types: Record<string, string> = {
    '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css',
    '.json': 'application/json', '.bin': 'application/octet-stream',
  }
  const host = createServer((req, res) => {
    const route = req.url ?? ''
    if (!route.startsWith('/publication/') || route.includes('..')) {
      res.writeHead(404).end()
      return
    }
    const resource = join(dir, route === '/publication/' ? '/publication/index.html' : route)
    if (!existsSync(resource)) {
      res.writeHead(404).end()
      return
    }
    res.writeHead(200, { 'Content-Type': types[extname(resource)] ?? 'application/octet-stream' }).end(readFileSync(resource))
  })
  try {
    git(dir, 'clone', '--no-checkout', '--shared', project!, path)
    writeFileSync(join(path, record), 'PRIVATE_READING_STATE')
    writeFileSync(join(path, '.git', 'claristruct-progress.json'), 'PRIVATE_PROGRESS')
    execFileSync(binary, ['build', '--project', path, '--ref', B, '--base', A, '--scope', 'projects/1d-pic', ...assetArgs, '--output', out])
    const output = readdirSync(out, { recursive: true }).map(String)
    expect(output.some(name => name.endsWith('.bin'))).toBe(true)
    expect(output.some(name => name.includes('claristruct-progress') || name.includes(record) || name.includes('.git/'))).toBe(false)
    const manifest = JSON.parse(readFileSync(join(out, 'api/snapshot.json'), 'utf8')) as Snapshot
    expect(manifest.reading).toBeNull()
    expect(manifest.entries.map(entry => entry.path)).not.toContain('ARCHITECTURE.md')
    expect(manifest.entries.every(entry => entry.path === 'projects' || entry.path.startsWith('projects/1d-pic'))).toBe(true)
    const raw = output.filter(name => name.endsWith('.bin')).map(name => readFileSync(join(out, name), 'utf8'))
    expect(raw.some(bytes => bytes.includes('PRIVATE_READING_STATE') || bytes.includes('PRIVATE_PROGRESS'))).toBe(false)

    host.listen(0, '127.0.0.1')
    await once(host, 'listening')
    const port = (host.address() as { port: number }).port
    const address = 'http://127.0.0.1:' + port + '/publication/'
    const requests: string[] = []
    page.on('request', request => requests.push(request.method() + ' ' + request.url()))
    await page.goto(address)
    await expect(page.getByText('Static publication')).toBeVisible()
    await enterPic(page)
    await expect(page.getByRole('main').getByRole('button', { name: 'class Result', exact: true })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Reading', exact: true })).toHaveCount(0)
    await file(page, 'drift.py').click()
    await panel(page).getByRole('button', { name: 'Changes' }).click()
    await expect(panel(page).locator('.patch')).toContainText('+    x += v[:, 0] * dt')
    await capture(page, '09-static-publication')
    expect(requests.every(request => request.startsWith('GET ' + address))).toBe(true)
    expect(requests.some(request => request.endsWith('/action'))).toBe(false)
  } finally {
    if (host.listening) await new Promise<void>((resolve, reject) => host.close(error => error ? reject(error) : resolve()))
    rmSync(dir, { recursive: true, force: true })
  }
})

test('unchanged import statements show changed resolution and scoped builds redact rename endpoints', async ({ page, request }) => {
  const dir = mkdtempSync(join(tmpdir(), 'claristruct-relations-'))
  const path = join(dir, 'repo')
  const out = join(dir, 'site')
  mkdirSync(join(path, 'publish', 'pkg'), { recursive: true })
  mkdirSync(join(path, 'private'))
  let app: Awaited<ReturnType<typeof server>> | undefined
  try {
    git(path, 'init', '-q')
    writeFileSync(join(path, 'publish', 'pkg', '__init__.py'), '')
    writeFileSync(join(path, 'publish', 'pkg', 'consumer.py'), 'from .kernel import f\nfrom kernel import f\n')
    writeFileSync(join(path, 'publish', 'pkg', 'kernel.py'), 'def f():\n    return 1\n')
    writeFileSync(join(path, 'private', 'SECRET_NAME.txt'), 'exported after the move')
    const first = commit(path, 'Relations before')
    writeFileSync(join(path, record), JSON.stringify({ format: 1, commit: first }))
    git(path, 'mv', 'publish/pkg/kernel.py', 'private/HIDDEN_KERNEL.py')
    git(path, 'mv', 'private/SECRET_NAME.txt', 'publish/public.txt')
    const second = commit(path, 'Relations after')
    app = await server(path, second)
    const data = await snapshot(request, app.address)
    const resources = endpoint(app.address, data)
    const oldConsumer = data.base!.entries.find(entry => entry.name === 'consumer.py')!
    const index = await (await request.get(resources + 'base/structure/' + oldConsumer.id + '/index.json')).json()
    expect(index.Ok.imports.map((item: { targets: { evidence: string }[] }) => item.targets[0].evidence))
      .toEqual(['relative import', 'repository candidate'])
    await page.goto(app.address)
    await page.getByRole('button', { name: 'Enter publish', exact: true }).click()
    await expect(page.locator('[data-file$="consumer.py"]')).toContainText('imports changed')
    await file(page, 'consumer.py').click()
    await expect(panel(page).getByText(/Import removed.*relative import/)).toBeVisible()
    await expect(panel(page).getByText(/Import removed.*repository candidate/)).toBeVisible()

    execFileSync(binary, ['build', '--project', path, '--ref', second, '--base', first, '--scope', 'publish', ...assetArgs, '--output', out])
    const jsonFiles = readdirSync(join(out, 'api'), { recursive: true }).map(String).filter(name => name.endsWith('.json'))
    const allMetadata = jsonFiles.map(name => readFileSync(join(out, 'api', name), 'utf8')).join('\n')
    expect(allMetadata).not.toContain('SECRET_NAME')
    expect(allMetadata).not.toContain('HIDDEN_KERNEL')
    expect(allMetadata).toContain('exported after the move')
    expect(allMetadata).toContain('"kind":"deleted"')
    expect(allMetadata).toContain('"kind":"added"')
  } finally {
    if (app) await stop(app.process)
    rmSync(dir, { recursive: true, force: true })
  }
})
