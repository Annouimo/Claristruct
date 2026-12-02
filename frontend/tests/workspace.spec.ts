import { expect, test, type APIRequestContext } from '@playwright/test'
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { createServer } from 'node:http'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, extname, resolve } from 'node:path'
import type { View } from '../src/reader'

const binary = process.env.CLARISTRUCT_BIN || resolve('../target/debug/claristruct')
const pic = process.env.PIC_WORKSPACE_FIXTURE
const principles = process.env.PRINCIPLES_WORKSPACE_FIXTURE
const evidence = process.env.CLARISTRUCT_EVIDENCE
const screenshot = async (page: import('@playwright/test').Page, name: string) => {
  if (evidence) { mkdirSync(evidence, { recursive: true }); await page.screenshot({ path: join(evidence, name) }) }
}

type Fixture = { project: string; base: string; target: string }
const fixture = (file: string): Fixture => JSON.parse(readFileSync(file, 'utf8'))
const cli = (...args: string[]) => execFileSync(binary, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] })
const git = (dir: string, ...args: string[]) => execFileSync('git', ['-C', dir, ...args], { encoding: 'utf8' }).trim()

function start(args: string[]): Promise<{ child: ChildProcess; url: string }> {
  return new Promise((ready, reject) => {
    const child = spawn(binary, args)
    const errors: string[] = []
    child.stderr?.on('data', chunk => errors.push(String(chunk)))
    child.once('error', reject)
    child.once('exit', code => reject(new Error('Server exited: ' + code + errors.join(''))))
    createInterface({ input: child.stdout! }).on('line', url => {
      if (url.startsWith('http://')) ready({ child, url })
    })
  })
}
const serve = (f: Fixture) => start(['serve', '--project', f.project, '--base', f.base, '--target', f.target, '--port', '0'])
async function stop(child: ChildProcess) {
  if (child.exitCode !== null) return
  child.kill()
  await once(child, 'exit')
}
async function model(request: APIRequestContext, url: string) {
  return (await (await request.get(url + 'api/reader.json')).json() as View).model
}
function minimal(dir: string) {
  mkdirSync(dir, { recursive: true })
  writeFileSync(join(dir, 'claristruct.toml'), '[[fields]]\nname="heading"\ntype="title"\nrequired=true\n')
  writeFileSync(join(dir, 'knowledge.toml'), 'heading="Workspace object"\n')
}
function commit(dir: string) {
  git(dir, 'add', '-A')
  git(dir, '-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid', 'commit', '-qm', 'fixture')
  return git(dir, 'rev-parse', 'HEAD')
}

test('formal reader uses arbitrary fields and scoped objects; comparison has a guarded API', async ({ page, request }) => {
  const root = mkdtempSync(join(tmpdir(), 'claristruct-workspace-'))
  let child: ChildProcess | undefined
  try {
    git(root, 'init', '-q', '-b', 'main')
    const a = join(root, 'alpha'), b = join(root, 'beta')
    minimal(a); minimal(b)
    writeFileSync(join(b, 'private.txt'), 'OUTSIDE_WORKSPACE')
    const head = commit(root)
    writeFileSync(join(b, 'oversized.bin'), Buffer.alloc(3 * 1024 * 1024))
    writeFileSync(join(a, 'knowledge.toml'), 'heading="Updated object"\n')
    const running = await start(['serve', '--project', a, '--base', head, '--port', '0'])
    child = running.child
    const data = await model(request, running.url)
    expect(data.workspace_prefix).toBe('alpha')
    expect(data.files.every(file => !file.path.includes('beta'))).toBe(true)
    expect(JSON.stringify(data)).not.toContain('OUTSIDE_WORKSPACE')
    expect(new Set(data.changes.map(change => change.id)).size).toBe(data.changes.length)
    await page.goto(running.url + '#object=.')
    await expect(page.getByRole('heading', { name: 'Workspace object' })).toBeVisible()
    expect(data.target).toBe(head)
    expect(data.changes).toHaveLength(0)
    await page.getByRole('button', { name: '基准知识' }).click()
    await expect(page.getByRole('heading', { name: 'Workspace object' })).toBeVisible()
    const view = await (await request.get(running.url + 'api/reader.json')).json()
    const rejected = await request.post(running.url + 'api/reader/' + view.token, {
      headers: { Origin: 'https://invalid.example' }, data: { action: 'diff', path: null },
    })
    expect(rejected.status()).toBe(403)
    const badPath = await request.post(running.url + 'api/reader/' + view.token, {
      headers: { Origin: new URL(running.url).origin }, data: { action: 'diff', path: '../beta/private.txt' },
    })
    expect(badPath.status()).toBe(409)
    const second = commit(root)
    await page.getByRole('button', { name: '目标知识' }).click()
    await expect(page.getByRole('heading', { name: 'Workspace object' })).toBeVisible()
    await page.getByRole('button', { name: '刷新', exact: true }).click()
    await expect(page.getByRole('heading', { name: 'Updated object' })).toBeVisible()
    await expect.poll(async () => (await model(request, running.url)).target).toBe(second)
    await page.getByLabel('目标版本').fill(head)
    await page.getByRole('button', { name: '比较', exact: true }).click()
    await expect.poll(async () => (await model(request, running.url)).target).toBe(head)
    expect((await model(request, running.url)).changes).toHaveLength(0)
  } finally { if (child) await stop(child); rmSync(root, { recursive: true, force: true }) }
})

test('real PIC references, navigation, local diff and isolated experiment', async ({ page, request }) => {
  test.skip(!pic, 'Set PIC_WORKSPACE_FIXTURE to scripts/workspace-fixtures.py JSON')
  const input = fixture(pic!)
  const { child, url } = await serve(input)
  try {
    const data = await model(request, url)
    expect(data.workspace.order).toEqual(['.', 'src/pic1d/domain', 'src/pic1d/kernels'])
    expect(data.workspace.order_valid).toBe(true)
    expect(data.baseline_workspace?.schema).not.toBeNull()
    expect(data.workspace.dependencies.some(item => item.owner === 'src/pic1d/kernels' && item.status === 'declared')).toBe(true)
    expect(data.changes.some(change => change.path.endsWith('particles.py') && change.objects.includes('src/pic1d/domain'))).toBe(true)
    await page.goto(url)
    await expect(page.getByRole('heading', { name: '自由漂移研究', exact: true })).toBeVisible()
    await page.getByRole('button', { name: /交互说明/ }).click()
    const frame = page.frameLocator('iframe[title="reading-example.mdx"]')
    await expect(frame.locator('.katex')).toBeVisible()
    await frame.getByText('查看工作区说明').click()
    await expect(frame.getByText('实际实现和测试保留在原项目文件中。')).toBeVisible()
    expect(await frame.locator('body').evaluate(() => {
      try { return Boolean(parent.document.body) } catch { return false }
    })).toBe(false)
    await page.getByRole('button', { name: '关闭' }).click()
    await page.getByRole('button', { name: '下一对象 →' }).click()
    await expect(page.getByRole('heading', { name: '粒子状态' })).toBeVisible()
    await page.getByRole('button', { name: '位置更新 ↗' }).click()
    await expect(page.getByRole('dialog').getByText(/按速度和时间步长/)).toBeVisible()
    await page.getByRole('button', { name: '打开知识对象' }).click()
    await expect(page.getByRole('heading', { name: '位置更新' })).toBeVisible()
    const source = page.getByRole('region', { name: 'src/pic1d/kernels/drift.py' })
    await expect(source.locator('.hljs-keyword').first()).toBeVisible()
    await source.getByRole('button', { name: /反向关联/ }).first().click()
    await expect(page.getByRole('dialog').getByText('反向关联', { exact: true })).toBeVisible()
    await page.getByRole('button', { name: '关闭' }).click()
    await source.getByRole('button', { name: '深入阅读' }).click()
    await expect(page.getByRole('dialog').getByText(/原引用范围/)).toBeVisible()
    await page.getByRole('button', { name: '关闭' }).click()
    await page.getByRole('button', { name: /^变更索引/ }).click()
    const changes = page.getByRole('dialog')
    await changes.locator('.index-file').filter({ hasText: 'src/pic1d/domain/particles.py' }).getByRole('button', { name: '文件 Diff' }).click()
    await expect(changes.locator('.raw-diff')).toContainText('particles.py')
    await page.getByRole('button', { name: '关闭' }).click()
    await page.getByRole('button', { name: '目标知识' }).click()
    await screenshot(page, 'workspace-pic.png')
    await page.emulateMedia({ colorScheme: 'dark' })
    await page.setViewportSize({ width: 390, height: 844 })
    await expect(page.getByRole('navigation', { name: '知识目录' })).toBeVisible()
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390)
    await screenshot(page, 'workspace-pic-narrow-dark.png')
  } finally { await stop(child) }
})

test('real pure principles and explicit fallback for pre-protocol history', async ({page, request}) => {
  test.skip(!principles, 'Set PRINCIPLES_WORKSPACE_FIXTURE to scripts/workspace-fixtures.py JSON')
  const input = fixture(principles!)
  const { child, url } = await serve(input)
  try {
    const study = await model(request, url)
    expect(study.workspace.coverage['知识组织与维护.md'].category).toBe('direct')
    const read = JSON.parse(cli('read', '--project', input.project, '--target', input.target, '--object', 'topics/ownership', '--json'))
    expect(read.object.interface).toContain('权威来源')
    await page.goto(url + '#object=topics%2Fownership')
    await expect(page.getByRole('heading', { name: '知识组织与维护', exact: true })).toBeVisible()
    await page.getByRole('button', { name: '基准知识' }).click()
    await expect(page.getByRole('heading', { name: '此快照缺少有效知识工作区' })).toBeVisible()
    await page.getByRole('button', { name: '完整 Diff' }).click()
    await expect(page.getByRole('dialog').locator('.raw-diff')).toContainText('knowledge.toml')
  } finally { await stop(child) }
})

test('prebuilt static workspace works below an HTTP subpath without local API', async ({page, request}) => {
  const directory = process.env.WORKSPACE_STATIC_SITE
  test.skip(!directory, 'Set WORKSPACE_STATIC_SITE to the prebuilt PIC directory')
  if (pic) {
    const running = await serve(fixture(pic))
    try {
      const exported = JSON.parse(await readFile(join(directory!, 'api', 'reader.json'), 'utf8')) as View
      const local = await model(request, running.url)
      expect(exported.model.workspace).toEqual(local.workspace)
      expect(exported.model.baseline_workspace).toEqual(local.baseline_workspace)
      expect(exported.model.changes).toEqual(local.changes)
    } finally { await stop(running.child) }
  }
  const host = createServer(async (req, res) => {
    const mime: Record<string,string> = { '.json': 'application/json', '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css' }
    if (!req.url?.startsWith('/site/') || req.url.includes('..')) { res.writeHead(404).end(); return }
    try {
      const path = join(directory!, req.url.slice('/site/'.length) || 'index.html')
      res.writeHead(200, { 'content-type': mime[extname(path)] }).end(await readFile(path))
    } catch { res.writeHead(404).end() }
  })
  host.listen(0, '127.0.0.1')
  await once(host, 'listening')
  const url = 'http://127.0.0.1:' + (host.address() as {port:number}).port + '/site/'
  try {
    const unexpected: string[] = []
    await page.route('**/*', route => {
      if (route.request().method() === 'GET' && route.request().url().startsWith(url)) return route.continue()
      unexpected.push(route.request().url()); return route.abort()
    })
    await page.goto(url)
    await expect(page.getByText(/静态快照/)).toBeVisible()
    await page.getByRole('button', { name: /交互说明/ }).click()
    const frame = page.frameLocator('iframe[title="reading-example.mdx"]')
    await frame.getByText('查看工作区说明').click()
    await expect(frame.getByText('实际实现和测试保留在原项目文件中。')).toBeVisible()
    await page.getByRole('button', { name: '关闭' }).click()
    await page.getByRole('button', { name: '基准知识' }).click()
    await expect(page.getByRole('heading', { name: '自由漂移研究', exact: true })).toBeVisible()
    expect(unexpected).toEqual([])
    await screenshot(page, 'workspace-static.png')
  } finally { host.close() }
})

test('invalid workspace is readable; check fails without executing code', async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), 'claristruct-invalid-'))
  let child: ChildProcess | undefined
  try {
    git(dir, 'init', '-q')
    minimal(dir)
    writeFileSync(join(dir, 'invalid.py'), 'raise SystemExit("never run from analysis")\n')
    writeFileSync(join(dir, '.claristructignore'), 'private.txt\n')
    writeFileSync(join(dir, 'private.txt'), 'SECRET_SENTINEL\n')
    const head = commit(dir)
    expect(() => cli('check', '--project', dir, '--target', head)).toThrow()
    const running = await serve({ project: dir, base: 'empty', target: head })
    child = running.child
    await page.goto(running.url)
    await expect(page.getByRole('heading', { name: 'Workspace object' })).toBeVisible()
    await page.getByRole('button', { name: /^检查 ·/ }).click()
    await expect(page.getByRole('dialog').getByText(/Uncovered Python behavior/)).toBeVisible()
    await page.getByRole('button', { name: '关闭' }).click()
    await page.getByRole('button', { name: /^变更索引/ }).click()
    await expect(page.getByRole('button', { name: 'private.txt', exact: true })).toBeVisible()
    await page.getByRole('button', { name: '完整 Diff' }).click()
    await expect(page.getByRole('dialog').locator('.raw-diff')).toContainText('knowledge.toml')
    await expect(page.getByRole('dialog').locator('.raw-diff')).not.toContainText('SECRET_SENTINEL')
  } finally { if(child) await stop(child); rmSync(dir, { recursive: true, force: true }) }
})
