import { test, expect, type Page } from '@playwright/test'
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { once } from 'node:events'
import { mkdtempSync, writeFileSync, rmSync, symlinkSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'

const commitA = '190207d2233d368e546e29a8efe38755bfe1aefd'
const commitB = '706ed1b2d616d074146ad3e925bb39bdb7388a3b'
const project = process.env.PIC_PROJECT
const evidence = process.env.CLARISTRUCT_EVIDENCE
const binary = process.env.CLARISTRUCT_BIN ?? resolve('../target/debug/claristruct')
const git = (cwd: string, ...args: string[]) => execFileSync('git', args, { cwd, encoding: 'utf8' }).trim()

async function server(path: string, ref: string) {
  const process = spawn(binary, ['server', '--project', path, '--ref', ref, '--port', '0', '--assets', resolve('dist')])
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

function file(page: Page, name: string) {
  return page.getByRole('main').getByRole('button', { name, exact: true })
}

async function compareBlobs(page: Page, address: string, commit: string, suffixes: string[]) {
  const snapshot = await (await page.request.get(address + 'api/snapshot')).json()
  for (const suffix of suffixes) {
    const entry = snapshot.entries.find((entry: { path: string }) => entry.path === 'projects/1d-pic/' + suffix)
    expect(entry, suffix).toBeDefined()
    const response = await page.request.get(address + 'api/blob/' + entry.id)
    expect(response.ok()).toBe(true)
    expect(await response.body()).toEqual(execFileSync('git', ['show', commit + ':' + entry.path], { cwd: project }))
  }
}

async function openPic(page: Page, address: string, commit: string) {
  await page.goto(address)
  await expect(page.locator('.version code')).toHaveText(commit)
  await page.getByRole('button', { name: 'Enter projects/1d-pic', exact: true }).click()
  await expect(page.getByRole('heading', { name: '1d-pic', exact: true })).toBeVisible()
}

test('B links committed design, package structure, Particles, advance, drift, Simulation and Result', async ({ page }) => {
  test.skip(!project, 'Set PIC_PROJECT to the real Git repository to validate A/B')
  const app = await server(project!, commitB)
  try {
    await openPic(page, app.address, commitB)
    await compareBlobs(page, app.address, commitB, [
      'DESIGN.md', 'src/pic1d/domain/particles.py', 'src/pic1d/kernels/drift.py',
      'src/pic1d/application/simulation.py', 'src/pic1d/analysis/result.py',
    ])
    await page.getByRole('button', { name: /Read DESIGN.md/ }).click()
    await expect(page.getByRole('heading', { name: '1D PIC 设计备忘' })).toBeVisible()
    if (evidence) await page.screenshot({ path: join(evidence, 'pic-design.png') })
    await page.getByRole('link', { name: 'ARCHITECTURE.md' }).first().click()
    await expect(page.locator('.reader-title h2')).toHaveText('ARCHITECTURE.md')
    await page.getByRole('button', { name: 'Enter src/pic1d', exact: true }).click()
    for (const pkg of ['application', 'domain', 'kernels', 'recording', 'analysis']) {
      await expect(page.getByRole('button', { name: 'Enter ' + pkg, exact: true })).toBeVisible()
    }
    await file(page, 'particles.py').click()
    await page.getByRole('button', { name: /class Particles:/ }).click()
    await page.getByRole('button', { name: /def advance\(self, dt: float\)/ }).click()
    await expect(page.getByRole('region', { name: 'Source code' })).toContainText('drift(self.x, self.v, dt)')
    if (evidence) await page.screenshot({ path: join(evidence, 'pic-structure.png') })
    await page.getByRole('button', { name: /drift\.py · drift/ }).click()
    await expect(page.getByRole('heading', { name: 'drift', exact: true })).toBeVisible()
    await expect(page.getByRole('region', { name: 'Source code' })).toContainText('x += v[:, 0] * dt')
    await page.getByRole('button', { name: 'Full original' }).click()
    await expect(page.getByRole('region', { name: 'Source code' })).toContainText('import numpy as np')
    await file(page, 'simulation.py').click()
    await page.getByRole('button', { name: /class Simulation:/ }).click()
    await page.getByRole('button', { name: /def step\(self\)/ }).click()
    await expect(page.getByRole('region', { name: 'Source code' })).toContainText('self.particles.advance(self.dt)')
    await file(page, 'result.py').click()
    await page.getByRole('button', { name: /class Result:/ }).click()
    await expect(page.getByRole('button', { name: /def __getitem__/ })).toBeVisible()
    if (evidence) await page.screenshot({ path: join(evidence, 'pic-result.png') })
    await page.getByRole('navigation', { name: 'Observation scope' }).getByRole('button', { name: '1d-pic' }).click()
    await expect(page.getByRole('heading', { name: '1d-pic', exact: true })).toBeVisible()
    await expect(page.getByRole('heading', { name: 'result.py', exact: true })).toBeVisible()
  } finally {
    await stop(app.process)
  }
})

test('A retains the older drift and load_result without a Result class', async ({ page }) => {
  test.skip(!project, 'Set PIC_PROJECT to the real Git repository to validate A/B')
  const app = await server(project!, commitA)
  try {
    await openPic(page, app.address, commitA)
    await compareBlobs(page, app.address, commitA, ['src/pic1d/kernels/drift.py', 'src/pic1d/analysis/result.py'])
    await page.getByRole('button', { name: 'Enter src/pic1d', exact: true }).click()
    await file(page, 'result.py').click()
    await expect(page.getByRole('button', { name: /def load_result\(path\):/ })).toBeVisible()
    await expect(page.getByRole('button', { name: /class Result/ })).toHaveCount(0)
    await file(page, 'drift.py').click()
    await page.getByRole('button', { name: /def drift/ }).click()
    await expect(page.getByRole('region', { name: 'Source code' })).toContainText('return x + v[:, 0] * dt')
    if (evidence) await page.screenshot({ path: join(evidence, 'pic-a-drift.png') })
  } finally {
    await stop(app.process)
  }
})

test('untrusted content stays inert and requests are scoped to tree entries and loopback Host', async ({ page, request }) => {
  const path = mkdtempSync(join(tmpdir(), 'claristruct-browser-'))
  let app: Awaited<ReturnType<typeof server>> | undefined
  try {
    git(path, 'init', '-q')
    writeFileSync(join(path, 'design.md'), '# Safe text\n\n<script>window.injected = 1</script>\n\n![remote](https://example.invalid/a.png)\n\n[committed](./%E7%B2%92%20%23.txt)\n\n[missing](../../outside.txt)\n\n[x](javascript:alert(1))')
    writeFileSync(join(path, '粒 #.txt'), 'committed text\r\n')
    writeFileSync(join(path, 'unsafe.html'), '<script>window.injected = 1</script>')
    writeFileSync(join(path, 'broken.py'), 'def broken(\n')
    writeFileSync(join(path, 'blob.bin'), Buffer.from([0, 255]))
    if (process.platform !== 'win32') symlinkSync('/outside.txt', join(path, 'link'))
    git(path, 'add', '--all')
    git(path, '-c', 'user.name=Test', '-c', 'user.email=test@example.com', 'commit', '-qm', 'fixture')
    writeFileSync(join(path, '粒 #.txt'), 'staged')
    git(path, 'add', '--', '粒 #.txt')
    writeFileSync(join(path, '粒 #.txt'), 'uncommitted')
    app = await server(path, 'HEAD')
    const outside: string[] = []
    page.on('request', item => {
      if (!item.url().startsWith(app!.address)) outside.push(item.url())
    })
    await page.goto(app.address)
    await file(page, 'design.md').click()
    await expect(page.getByRole('heading', { name: 'Safe text' })).toBeVisible()
    await expect(page.locator('.prose script, .prose img, .prose a[href^="javascript:"]')).toHaveCount(0)
    expect(outside).toEqual([])
    await expect(page.getByRole('link', { name: 'missing' })).toHaveAttribute('aria-disabled', 'true')
    await page.getByRole('link', { name: 'committed' }).click()
    await expect(page.getByRole('region', { name: 'Source code' })).toContainText('committed text')
    await file(page, 'broken.py').click()
    await expect(page.getByText('Python syntax errors.', { exact: false })).toBeVisible()
    await page.getByRole('button', { name: 'Full original' }).click()
    await expect(page.getByRole('region', { name: 'Source code' })).toContainText('def broken(')
    await file(page, 'blob.bin').click()
    await expect(page.getByText('Binary or non-UTF-8 content.', { exact: false })).toBeVisible()
    if (process.platform !== 'win32') {
      await file(page, 'link').click()
      await expect(page.getByText('Git symlink target text')).toBeVisible()
      await expect(page.getByRole('region', { name: 'Source code' })).toContainText('/outside.txt')
    }
    const overview = await (await request.get(app.address + 'api/snapshot')).json()
    const htmlId = overview.entries.find((entry: { name: string }) => entry.name === 'unsafe.html').id
    const html = await request.get(app.address + 'api/blob/' + htmlId)
    expect(html.headers()['content-type']).toContain('text/plain')
    expect(html.headers()['x-content-type-options']).toBe('nosniff')
    expect(await html.text()).toBe('<script>window.injected = 1</script>')
    expect((await request.get(app.address + 'api/blob/99999')).status()).toBe(404)
    expect((await request.get(app.address + 'api/blob/%2Fetc%2Fpasswd')).status()).toBe(400)
    expect((await request.get(app.address + 'api/snapshot', { headers: { Host: 'example.invalid' } })).status()).toBe(403)
    expect((await request.get(app.address + 'api/snapshot', { headers: { 'Sec-Fetch-Site': 'cross-site' } })).status()).toBe(403)
    expect((await request.post(app.address + 'api/blob/' + htmlId)).status()).toBe(405)
  } finally {
    if (app) await stop(app.process)
    rmSync(path, { recursive: true, force: true })
  }
})

test('narrow viewport keeps the map and reader usable', async ({ page }) => {
  test.skip(!project, 'Set PIC_PROJECT to the real Git repository')
  const app = await server(project!, commitB)
  try {
    await page.setViewportSize({ width: 390, height: 844 })
    await openPic(page, app.address, commitB)
    await page.getByRole('button', { name: 'Enter src/pic1d', exact: true }).click()
    await file(page, 'particles.py').click()
    await page.getByRole('button', { name: /class Particles:/ }).click()
    await expect(page.getByRole('heading', { name: 'Particles', exact: true })).toBeVisible()
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390)
    if (evidence) await page.screenshot({ path: join(evidence, 'pic-narrow.png'), fullPage: true })
  } finally {
    await stop(app.process)
  }
})
