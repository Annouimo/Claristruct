import { expect, test, type APIRequestContext } from '@playwright/test'
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { createServer } from 'node:http'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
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

test('formal reader uses arbitrary fields and scoped objects; committed reader serves an isolated static bundle', async ({ page, request }) => {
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
    await page.getByRole('button', { name: '查看基准' }).click()
    await expect(page.getByRole('heading', { name: 'Workspace object' })).toBeVisible()
    const rejected = await request.post(running.url + 'api/reader/removed', {
      headers: { Origin: 'https://invalid.example' }, data: { action: 'diff', path: null },
    })
    expect(rejected.status()).toBe(403)
    commit(root)
    await page.getByRole('button', { name: '返回目标' }).click()
    await expect(page.getByRole('heading', { name: 'Workspace object' })).toBeVisible()
    expect((await model(request, running.url)).target).toBe(head)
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
    await page.keyboard.press('ArrowRight')
    await expect(page.getByRole('heading', { name: '粒子状态' })).toBeVisible()
    await page.getByRole('button', { name: '位置更新 ↗' }).click()
    await expect(page.getByRole('dialog').getByText(/按速度和时间步长/)).toBeVisible()
    await page.getByRole('button', { name: '打开知识对象' }).click()
    await expect(page.getByRole('heading', { name: '位置更新' })).toBeVisible()
    const source = page.getByRole('region', { name: 'src/pic1d/kernels/drift.py' })
    await page.emulateMedia({ colorScheme: 'light' })
    await expect(source.locator('.hljs-keyword').first()).toHaveCSS('color', 'rgb(103, 64, 99)')
    await expect(source.locator('.symbol').first()).toBeVisible()
    expect((await source.locator('.code-line code').allTextContents()).some(line => line.startsWith('    '))).toBe(true)
    await expect(page.getByRole('button', { name: '下一对象 →' })).toBeHidden()
    await source.getByRole('button', { name: /^src\/pic1d\/kernels\/drift\.py:/ }).click()
    const deep = page.getByRole('dialog')
    await expect(deep.getByRole('button', { name: '扩大到整文件' })).toBeVisible()
    await expect(deep.locator('.knowledge-source')).toHaveCount(1)
    await expect(deep.locator('.hljs-keyword').first()).toHaveCSS('color', 'rgb(103, 64, 99)')
    await page.getByRole('button', { name: '关闭' }).click()
    await page.getByRole('button', { name: '变更', exact: true }).click()
    const changes = page.getByRole('dialog')
    await changes.locator('.index-file').filter({ hasText: 'src/pic1d/domain/particles.py' }).getByRole('button', { name: '文件 Diff' }).click()
    await expect(changes.locator('.comparison-line').first()).toBeVisible()
    await changes.getByRole('button', { name: '原始 patch' }).click()
    await expect(changes.locator('.raw-diff')).toContainText('particles.py')
    await page.keyboard.press('Escape')
    await screenshot(page, 'workspace-pic.png')
    await page.emulateMedia({ colorScheme: 'dark' })
    await page.setViewportSize({ width: 390, height: 844 })
    await expect(page.getByRole('navigation', { name: '知识目录' })).toBeVisible()
    await expect(source.locator('.hljs-keyword').first()).toHaveCSS('color', 'rgb(223, 178, 215)')
    await expect(page.getByRole('button', { name: '下一对象 →' })).toBeVisible()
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
    await expect(page.getByRole('heading', { name: '1 知识组织与维护', exact: true })).toBeVisible()
    await page.getByRole('button', { name: '查看基准' }).click()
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
    await expect(page.getByRole('button', { name: '查看基准', exact:true })).toBeVisible()
    await page.getByRole('button', { name: /交互说明/ }).click()
    const frame = page.frameLocator('iframe[title="reading-example.mdx"]')
    await frame.getByText('查看工作区说明').click()
    await expect(frame.getByText('实际实现和测试保留在原项目文件中。')).toBeVisible()
    await page.getByRole('button', { name: '关闭' }).click()
    await page.getByRole('button', { name: '查看基准' }).click()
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
    await page.getByRole('button', { name: '检查有错误', exact: true }).click()
    await expect(page.getByRole('dialog').getByText(/Uncovered Python behavior/)).toBeVisible()
    await page.getByRole('button', { name: '关闭' }).click()
    await page.getByRole('button', { name: '变更', exact: true }).click()
    await expect(page.getByRole('button', { name: 'private.txt', exact: true })).toBeVisible()
    await page.getByRole('button', { name: '完整 Diff' }).click()
    await expect(page.getByRole('dialog').locator('.raw-diff')).toContainText('knowledge.toml')
    await expect(page.getByRole('dialog').locator('.raw-diff')).not.toContainText('SECRET_SENTINEL')
  } finally { if(child) await stop(child); rmSync(dir, { recursive: true, force: true }) }
})

test('declared Markdown is pinned to its own snapshot and cannot export adjacent repository files', async ({page, request}) => {
  const root = mkdtempSync(join(tmpdir(), 'claristruct-documents-'))
  let running: Awaited<ReturnType<typeof serve>> | undefined
  const exportRoot = mkdtempSync(join(tmpdir(), 'claristruct-aux-bundle-'))
  try {
    git(root, 'init', '-q')
    const project = join(root, 'project')
    minimal(project)
    mkdirSync(join(root, 'other'))
    mkdirSync(join(root, '.claristruct'))
    writeFileSync(join(root, 'AGENTS.md'), '# Committed rules\n\n[Undeclared](private.md)\n')
    writeFileSync(join(root, 'private.md'), 'PRIVATE_SENTINEL')
    const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jWdkAAAAASUVORK5CYII=', 'base64')
    writeFileSync(join(root, 'approved.png'), png)
    writeFileSync(join(root, 'unlisted.png'), png)
    writeFileSync(join(root, 'ignored.md'), 'IGNORE_SENTINEL')
    writeFileSync(join(root, '.claristructignore'), 'ignored.md\n')
    writeFileSync(join(root, '.claristruct', 'review.json'), 'RECORD_SENTINEL')
    writeFileSync(join(root, 'other', 'claristruct.toml'), 'title="Other"')
    writeFileSync(join(root, 'other', 'design.md'), 'OTHER_SENTINEL')
    symlinkSync('private.md', join(root, 'shortcut.md'))
    writeFileSync(join(project, 'local.md'), '# Local notes\n\n$E = mc^2$\n\n```typescript\nconst reading: number = 1\n```\n')
    const schema = join(project, 'claristruct.toml')
    writeFileSync(schema, `
[[fields]]
name="heading"
type="title"
required=true
description="Name the object within its scope."
[[documents]]
title="Local notes"
path="local.md"
[[documents]]
title="Collaboration"
path="repo:/AGENTS.md"
resources=["repo:/approved.png"]
[[documents]]
title="External workspace"
path="repo:/other/design.md"
[[documents]]
title="Ignored"
path="repo:/ignored.md"
[[documents]]
title="Symlink"
path="repo:/shortcut.md"
[[documents]]
title="Escape"
path="repo:/../private.md"
[external.tools]
title="Tool reference"
scope="Only the declared interface"
source="https://example.com/"
`)
    const base = commit(root)
    writeFileSync(join(root, 'AGENTS.md'), '# Revised committed rules\n\n![Approved](approved.png) ![Unlisted](unlisted.png)\n')
    const target = commit(root)
    writeFileSync(join(root, 'AGENTS.md'), '# UNCOMMITTED_SENTINEL\n')
    running = await serve({project, base, target})
    const data = await model(request, running.url)
    expect(data.workspace.coverage['local.md'].category).toBe('direct')
    expect(data.workspace.coverage['repo:/AGENTS.md'].owner).toBeNull()
    expect(data.workspace.coverage['repo:/approved.png']?.via).toBe('repo:/AGENTS.md')
    expect(data.files.some(file => file.path === 'repo:/unlisted.png')).toBe(false)
    expect(data.workspace.diagnostics.filter(item => item.category === 'structure')).toHaveLength(4)
    expect(data.knowledge_changes).toContainEqual(expect.objectContaining({kind:'document', key:'repo:/AGENTS.md', status:'modified'}))
    const excluded = /PRIVATE_SENTINEL|IGNORE_SENTINEL|OTHER_SENTINEL|RECORD_SENTINEL|UNCOMMITTED_SENTINEL/
    expect(JSON.stringify(data)).not.toMatch(excluded)
    const context = JSON.parse(cli('read','--project',project,'--target',target,'--base',base,'--object','.','--context'))
    expect(context.context.target).toBe(target)
    expect(context.context.documents.map((doc: {path:string}) => doc.path)).toEqual(['local.md','repo:/AGENTS.md'])
    expect(JSON.stringify(context)).not.toMatch(excluded)
    const out = join(exportRoot, 'site')
    cli('build','--project',project,'--base',base,'--target',target,'--scope','.','--output',out)
    const staticData = readFileSync(join(out, 'api', 'reader.json'), 'utf8')
    expect(staticData).not.toMatch(excluded)
    expect(JSON.parse(staticData).model.workspace).toEqual(data.workspace)

    await page.goto(running.url)
    const directory = page.getByRole('navigation', { name: '知识目录' })
    await expect(directory.getByRole('button', { name:'Collaboration', exact:true })).toBeHidden()
    await page.locator('.project-name').click()
    await page.getByRole('button', { name:'Collaboration', exact:true }).click()
    await expect(page.getByRole('heading', { name:'Revised committed rules' })).toBeVisible()
    await expect(page.getByRole('img', {name:'Approved'})).toHaveAttribute('src', /^data:image\/png;base64,/)
    await expect(page.getByRole('img', {name:'Unlisted'})).toHaveCount(0)
    await page.getByRole('button', { name:'查看基准', exact:true }).click()
    await expect(page.getByRole('heading', { name:'Committed rules' })).toBeVisible()
    await page.locator('.project-name').click()
    await page.getByRole('button', { name:'Local notes', exact:true }).click()
    await expect(page.locator('.knowledge-page math')).toBeVisible()
    await expect(page.locator('.knowledge-page pre .hljs-keyword').first()).toBeVisible()
    await page.keyboard.press('ArrowRight')
    await expect(page.getByRole('heading', { name:'Local notes', exact:true })).toBeVisible()
    await page.locator('.project-name').click()
    await page.getByRole('button', { name:'Tool reference', exact:true }).click()
    await expect(page.getByRole('heading', { name:'Tool reference', exact:true })).toBeVisible()
    await page.locator('.project-name').click()
    await page.getByRole('button', { name:'帮助', exact:true }).click()
    await expect(page.getByRole('dialog').getByText('Esc', {exact:true})).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('dialog')).toBeHidden()
    await screenshot(page, 'auxiliary-navigation.png')
  } finally { if (running) await stop(running.child); rmSync(root, {recursive:true,force:true}); rmSync(exportRoot, {recursive:true,force:true}) }
})

test('real PIC publication preserves auxiliary documents and source colors under a subpath', async ({page}) => {
  const directory = process.env.PIC_OPTIMIZATION_SITE
  test.skip(!directory, 'Set PIC_OPTIMIZATION_SITE to the fixed PIC acceptance build')
  const host = createServer(async (req, res) => {
    const mime: Record<string, string> = {'.html':'text/html', '.js':'text/javascript', '.css':'text/css', '.json':'application/json'}
    const pathname = req.url?.split('?')[0]
    if (!pathname?.startsWith('/reading/pic/') || pathname.includes('..')) { res.writeHead(404).end(); return }
    try {
      const path = join(directory!, pathname.slice('/reading/pic/'.length) || 'index.html')
      res.writeHead(200, {'content-type':mime[extname(path)]}).end(await readFile(path))
    } catch { res.writeHead(404).end() }
  })
  host.listen(0, '127.0.0.1')
  await once(host, 'listening')
  const url = 'http://127.0.0.1:' + (host.address() as {port:number}).port + '/reading/pic/'
  try {
    await page.route('**/*', route => route.request().method() === 'GET' && route.request().url().startsWith(url)
      ? route.continue() : route.abort())
    await page.emulateMedia({colorScheme:'light'})
    await page.goto(url)
    await expect(page.getByRole('button', { name: '查看基准', exact:true })).toBeVisible()
    await page.locator('.project-name').click()
    await page.getByRole('button', {name:'协作规则', exact:true}).click()
    await expect(page.getByRole('heading', {name:'协作规则', exact:true})).toBeVisible()
    await expect(page.locator('.knowledge-page .prose')).toContainText(/审核/)
    await screenshot(page, 'real-pic-workspace.png')
    await page.getByRole('button', {name:'查看基准', exact:true}).click()
    await expect(page.getByRole('heading', {name:'此快照中没有对应节点'})).toBeVisible()
    await page.getByRole('button', {name:'返回目标', exact:true}).click()
    await page.locator('.project-name').click()
    await page.getByRole('button', {name:'原始文件', exact:true}).click()
    const dialog = page.getByRole('dialog')
    await dialog.getByRole('button', {name:'particles/motion/free_drift/drift.py', exact:true}).click()
    const baseKeyword = dialog.locator('.hljs-keyword').first()
    await expect(baseKeyword).toHaveCSS('color','rgb(103, 64, 99)')
    await expect(dialog.locator('.code-line').first()).toHaveAttribute('data-line','1')
    await expect(dialog.locator('.code-line code').filter({hasText:'def '})).not.toHaveCount(0)
    await screenshot(page, 'real-pic-source.png')
    await page.emulateMedia({colorScheme:'dark'})
    await expect(baseKeyword).toHaveCSS('color','rgb(223, 178, 215)')
    await dialog.getByRole('button', {name:'查看基准原文'}).click()
    await expect(dialog.locator('.code-line').first()).toHaveAttribute('data-side','base')
    await dialog.getByRole('button', {name:'返回'}).click()
    await expect(dialog.getByRole('button', {name:'particles/motion/free_drift/drift.py', exact:true})).toBeVisible()
  } finally { host.close() }
})

test('comparison resolves both symbol ranges and preserves independent directory and keyboard focus', async ({page, request}) => {
  const root = mkdtempSync(join(tmpdir(), 'claristruct-range-'))
  let running: Awaited<ReturnType<typeof serve>> | undefined
  try {
    git(root, 'init', '-q')
    minimal(root)
    writeFileSync(join(root, 'claristruct.toml'), `
[[fields]]
name="heading"
type="title"
required=true
[[fields]]
name="evidence"
type="code"
[[fields]]
name="summary"
type="text"
`)
    writeFileSync(join(root, 'knowledge.toml'), 'heading="Research root"\nevidence="impl.py#symbol:compute"\nsummary="Initial statement"\n')
    writeFileSync(join(root, 'impl.py'), 'def compute():\n    """Evidence\n    stays on two lines."""\n    # Keep this comment\n    return 1\n')
    for (let i = 0; i < 35; i++) {
      const directory = join(root, 'child-' + String(i).padStart(2,'0'))
      mkdirSync(directory)
      writeFileSync(join(directory, 'knowledge.toml'), 'heading="Knowledge ' + i + '"\n')
    }
    const base = commit(root)
    writeFileSync(join(root, 'knowledge.toml'), 'heading="Research root"\nevidence="impl.py#symbol:compute"\nsummary="Revised statement"\n')
    writeFileSync(join(root, 'impl.py'), '# new header\n\ndef compute():\n    """Evidence\n    stays on two lines."""\n    # Keep this comment\n    return 2\n')
    const target = commit(root)
    running = await serve({project:root,base,target})
    const data = await model(request, running.url)
    expect(data.knowledge_changes?.find(change => change.key === '.')?.fields).toEqual(['summary'])
    await page.emulateMedia({colorScheme:'light'})
    await page.goto(running.url)
    const main = page.getByRole('article', {name:'知识对象'})
    const source = main.getByRole('region', {name:'impl.py'})
    await expect(source.locator('.hljs-string').filter({hasText:'stays on two lines'})).toHaveCSS('color','rgb(63, 101, 59)')
    await expect(source.locator('.hljs-comment').filter({hasText:'Keep this comment'})).toHaveCSS('color','rgb(98, 95, 83)')
    await expect(source.locator('.hljs-number').last()).toHaveCSS('color','rgb(27, 83, 109)')
    await source.getByRole('button', {name:'Diff', exact:true}).click()
    const dialog = page.getByRole('dialog')
    await expect(dialog.getByText(/基准范围 1–5 · 目标范围 3–7/)).toBeVisible()
    await expect(dialog.locator('[data-side="base"][data-line="5"]')).toContainText('return 1')
    await expect(dialog.locator('[data-side="target"][data-line="7"]')).toContainText('return 2')
    await expect(dialog.locator('.edited.hljs-number').last()).toHaveCSS('color','rgb(27, 83, 109)')
    await expect(dialog.getByText('new header')).toBeHidden()
    await dialog.getByRole('button', {name:'展开上下文'}).click()
    await expect(dialog.getByText(/new header/)).toBeVisible()
    await page.keyboard.press('Escape')
    const directory = page.getByRole('navigation', {name:'知识目录'})
    await directory.getByRole('button', {name:/Knowledge 34$/}).click()
    await expect(main.getByRole('heading', {name:/Knowledge 34$/})).toBeVisible()
    await directory.getByRole('button', {name:/Knowledge 34$/}).focus()
    await page.keyboard.press('ArrowLeft')
    await expect(main.getByRole('heading', {name:/Knowledge 33$/})).toBeVisible()
  } finally { if (running) await stop(running.child); rmSync(root, {recursive:true,force:true}) }
})

test('real PIC appended design leaves all five existing records and code unmarked', async ({page, request}) => {
  const path = process.env.PIC_REVIEW_FIXTURE
  test.skip(!path, 'Set PIC_REVIEW_FIXTURE to the real PIC base and target fixture')
  const input = fixture(path!)
  const running = await start(['serve','--project',input.project,'--base',input.base,'--target',input.target,
    '--compare-base',input.target,'--compare-base',input.base,'--port','0'])
  try {
    const json = await model(request, running.url)
    const unchanged = json.files.find(file => file.path === 'particles/state/particles.py')!
    expect(unchanged.before).toBe(unchanged.after)
    const alternatives = await (await request.get(running.url + 'api/comparisons.json')).json()
    expect(alternatives).toHaveLength(2)
    expect((await model(request, running.url + 'comparison-1/')).target).toBe(json.target)
    await page.goto(running.url + '#object=particles&side=target')
    const records = page.locator('.knowledge-page .knowledge-record')
    await expect(records).toHaveCount(6)
    await expect(records.nth(5)).toContainText('add(x, v)')
    await expect(page.locator('.knowledge-page .field-change').filter({hasText:'新增'})).toHaveCount(1)
    for (let i = 0; i < 5; i++) {
      await expect(records.nth(i).locator('.field-change, .diff-add, .diff-remove')).toHaveCount(0)
    }
    await expect(page.getByRole('heading', {name:'具体设计', exact:true})).toHaveCount(1)
    const height = await page.locator('.knowledge-page').evaluate(node => ({
      viewport: node.clientHeight, content: node.querySelector('.knowledge-sheet')?.getBoundingClientRect().height,
    }))
    expect(height.viewport).toBeGreaterThan(690)
    expect(height.content).toBeGreaterThan(height.viewport)
    console.log('PIC particles at 1440×900:', height, JSON.stringify(json.workspace.reading_heights?.particles))
    await records.nth(5).scrollIntoViewIfNeeded()
    await screenshot(page, 'pic-appended-design.png')
    await page.getByRole('button', {name:'查看基准',exact:true}).click()
    await expect(records).toHaveCount(5)
    await expect(page.locator('.knowledge-page .field-change')).toHaveCount(0)
    await page.getByLabel('比较基准').selectOption('comparison-1')
    await expect(page).toHaveURL(/comparison-1\//)
    await expect(page).toHaveURL(/object=particles/)
    await page.getByRole('button', {name:'返回目标',exact:true}).click()
    await expect(records).toHaveCount(6)
  } finally { await stop(running.child) }
})

test('launcher builds the same fixed model and returns to its homepage', async ({page, request}) => {
  const inputPath = process.env.PIC_REVIEW_FIXTURE
  test.skip(!inputPath, 'Set PIC_REVIEW_FIXTURE to the real PIC base and target fixture')
  const input = fixture(inputPath!)
  const launcher = await start(['launcher','--no-browser','--port','0'])
  const direct = await serve(input)
  try {
    await page.goto(launcher.url)
    await page.getByLabel('工作区路径').fill(input.project)
    await page.getByLabel('目标版本').fill(input.target)
    await page.getByLabel('比较基准（以逗号分隔）').fill(input.base)
    await page.getByRole('button', {name:'查询提交'}).click()
    await expect(page.locator('#refs option').nth(2)).toHaveAttribute('value', /^[a-f0-9]{40}$/)
    await page.getByRole('button',{name:'构建并阅读'}).click()
    await expect(page).toHaveURL(/\/reading\/[a-f0-9]{32}\/$/)
    expect(await model(request,page.url())).toEqual(await model(request,direct.url))
    await page.getByRole('button', {name:'启动首页'}).click()
    await expect(page.getByRole('button',{name:'构建并阅读'})).toBeVisible()
    await page.getByLabel('工作区路径').fill(input.project)
    await page.getByLabel('目标版本').fill('does-not-exist')
    await page.getByRole('button',{name:'构建并阅读'}).click()
    await expect(page.getByRole('alert')).toContainText('Cannot resolve')
  } finally { await stop(launcher.child); await stop(direct.child) }
})

test('marks separate text edits on both sides and keeps changed math readable', async ({page}) => {
  const root = mkdtempSync(join(tmpdir(), 'claristruct-inline-diff-'))
  let running: Awaited<ReturnType<typeof serve>> | undefined
  try {
    git(root, 'init', '-q')
    minimal(root)
    writeFileSync(join(root, 'claristruct.toml'), `
[[fields]]
name="heading"
type="title"
required=true
[[fields]]
name="body"
type="text"
`)
    const write = (one: string, two: string, number: number) => writeFileSync(join(root, 'knowledge.toml'),
      'heading="Precision"\nbody=\'\'\'\n' + one + ' keep this middle phrase ' + two + '.\n\nUnchanged paragraph.\n\n$$ x = ' + number + ' $$\n\'\'\'\n')
    write('AAA','BBB',1)
    const base = commit(root)
    write('XXX','YYY',2)
    const target = commit(root)
    running = await serve({project:root,base,target})
    await page.goto(running.url)
    const contents = page.locator('.knowledge-page')
    const marks = contents.locator('mark')
    await expect(marks).toHaveText(['XXX','YYY'])
    await expect(contents.locator('.diff-block math')).toBeVisible()
    await expect(contents.getByText('Unchanged paragraph.').locator('mark')).toHaveCount(0)
    await page.getByRole('button',{name:'查看基准',exact:true}).click()
    await expect(marks).toHaveText(['AAA','BBB'])
    await page.goBack()
    await expect(marks).toHaveText(['XXX','YYY'])
    await page.goForward()
    await expect(marks).toHaveText(['AAA','BBB'])
    const menu = page.locator('.workspace-menu')
    await menu.locator('summary').click()
    await expect(menu).toHaveAttribute('open','')
    await page.keyboard.press('Escape')
    await expect(menu).not.toHaveAttribute('open','')
    await expect(menu.locator('summary')).toBeFocused()
  } finally { if (running) await stop(running.child); rmSync(root,{recursive:true,force:true}) }
})

test('latest PIC reader measures compact root and deep objects across migration', async ({page, request}) => {
  const input = process.env.PIC_LATEST_FIXTURE
  test.skip(!input, 'Set PIC_LATEST_FIXTURE to fixed PIC migration commits')
  const f = fixture(input!)
  const running = await start(['serve','--project',f.project,'--base',f.base,'--target',f.target,
    '--compare-base','bd0d3b8','--port','0'])
  try {
    const data = await model(request,running.url)
    await page.setViewportSize({width:1440,height:900})
    await page.emulateMedia({colorScheme:'light'})
    const measured: Record<string, unknown> = {}
    for (const path of ['.','particles','particles/state','particles/state/initialization']) {
      await page.goto(running.url + '#' + new URLSearchParams({object:path,side:'target'}))
      await expect(page.locator('.object-title h1')).toContainText(data.workspace.objects[path].title)
      measured[path] = await page.locator('.knowledge-sheet').evaluate(node => {
        const sheet = node.getBoundingClientRect()
        const parent = node.parentElement!.getBoundingClientRect()
        const prose = node.querySelector('.prose p')?.getBoundingClientRect()
        return {height:Math.round(sheet.height),viewport:Math.round(parent.height),width:Math.round(sheet.width),prose:Math.round(prose?.width ?? 0)}
      })
      await screenshot(page, 'reader-' + (path === '.' ? 'root' : path.replaceAll('/','-')) + '.png')
    }
    console.log('PIC layout geometry:', JSON.stringify(measured), JSON.stringify(
      Object.fromEntries(Object.keys(measured).map(path => [path,data.workspace.reading_heights?.[path]?.estimate]))))
    const last = 'particles/state/initialization'
    await page.getByLabel('比较基准').selectOption('comparison-1')
    await expect(page).toHaveURL(/comparison-1\//)
    await expect(page.locator('.object-title h1')).toContainText(data.workspace.objects[last].title)
    await page.setViewportSize({width:390,height:844})
    await page.emulateMedia({colorScheme:'dark'})
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390)
    await screenshot(page,'reader-initialization-narrow-dark.png')
  } finally { await stop(running.child) }
})
