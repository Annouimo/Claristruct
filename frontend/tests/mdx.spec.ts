import { expect, test } from '@playwright/test'
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { createServer } from 'node:http'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { readFile, mkdir } from 'node:fs/promises'
import { join, extname, resolve } from 'node:path'

const binary = process.env.CLARISTRUCT_BIN || resolve('../target/debug/claristruct')
const notes = process.env.MDX_NOTES_PROJECT
const pic = process.env.MDX_PIC_PROJECT
const evidence = process.env.CLARISTRUCT_EVIDENCE
const screenshot = async (page: import('@playwright/test').Page, name: string) => {
  if (evidence) { await mkdir(evidence, { recursive: true }); await page.screenshot({ path: join(evidence, name) }) }
}
function serve(project: string, base: string): Promise<{ child: ChildProcess; url: string }> {
  return new Promise((ready, reject) => {
    const child = spawn(binary, ['serve', '--project', project, '--base', base, '--target', 'HEAD', '--port', '0'])
    child.once('error', reject)
    child.once('exit', code => reject(new Error('Server exited: ' + code)))
    createInterface({ input: child.stdout! }).on('line', url => {
      if (url.startsWith('http://')) ready({ child, url })
    })
  })
}
async function stop(child: ChildProcess) {
  if (child.exitCode !== null) return
  child.kill()
  await once(child, 'exit')
}

test('renders original why-notes lectures and their interactive components inside Claristruct', async ({ page }) => {
  test.skip(!notes, 'Set MDX_NOTES_PROJECT after building the two original notes')
  const { child, url } = await serve(notes!, 'empty')
  try {
    await page.goto(url)
    const maxwell = page.frameLocator('iframe[title*="maxwell-equations"]')
    const continuity = page.frameLocator('iframe[title*="uniform-continuity"]')
    await expect(maxwell.locator('.katex').first()).toBeVisible()
    await expect(maxwell.locator('svg').first()).toBeVisible()
    const lab = maxwell.locator('.maxwell-lab').first()
    const control = lab.locator('[data-field="rotation"]')
    await control.click()
    await expect(control).toHaveAttribute('aria-pressed', 'true')
    await screenshot(page, 'why-notes-maxwell.png')
    const box = continuity.locator('continuity-box').first()
    const next = box.getByRole('button', { name: '小框右移' })
    const value = box.locator('[data-value]').first()
    await expect(next).toBeVisible()
    const before = await box.innerText()
    await next.click()
    await expect(box).not.toHaveText(before)
    if (await value.count()) await expect(value).toBeVisible()
    const frame = page.locator('iframe[title*="uniform-continuity"]')
    await expect(frame).toHaveAttribute('sandbox', 'allow-scripts')
    const isolated = await frame.contentFrame().locator('body').evaluate(() => {
      try { return Boolean(parent.document.body) } catch { return false }
    })
    expect(isolated).toBe(false)
    const apiRead = await frame.contentFrame().locator('body').evaluate(async (_, url) => {
      try { await fetch(url); return true } catch { return false }
    }, url + 'api/reader.json')
    expect(apiRead).toBe(false)
    await screenshot(page, 'why-notes-continuity.png')
  } finally { await stop(child) }
})

test('reconstructs two versions of unchanged PIC MDX and links source', async ({ page }) => {
  test.skip(!pic, 'Set MDX_PIC_PROJECT after building HEAD and HEAD^ of the PIC fixture')
  const { child, url } = await serve(pic!, 'HEAD^')
  try {
    const read = execFileSync(binary, ['read', '--project', pic!, '--target', 'HEAD',
      '--document', 'projects/1d-pic/topics/position/index.mdx', '--json'], { encoding: 'utf8' })
    expect(read).toContain('position-update')
    expect(JSON.parse(read).some((f: { ranges: { path: string }[] }) => f.ranges.some(r => r.path.endsWith('drift.py')))).toBe(true)
    await page.goto(url)
    const section = page.getByRole('region', { name: 'projects/1d-pic/topics/position/index.mdx' })
    const target = page.frameLocator('iframe[title$="目标"]').first()
    await expect(target.getByText('目标网格', { exact: false })).toBeVisible()
    await expect(target.locator('.katex').first()).toBeVisible()
    await expect(target.getByRole('img', { name: '网格示意图' })).toBeVisible()
    expect(await target.getByRole('img', { name: '网格示意图' }).evaluate((image: HTMLImageElement) => image.naturalWidth)).toBeGreaterThan(0)
    await target.getByRole('button', { name: '显示坐标' }).click()
    await expect(target.getByText('示意坐标：x = 1')).toBeVisible()
    await target.getByText('推导边界', { exact: true }).click()
    await expect(target.getByText('粒子位置不等于网格电荷密度。')).toBeVisible()
    await target.getByRole('link', { name: '源码', exact: true }).click()
    await expect(page.getByRole('region', { name: '关联实现' }).locator('.code-line').filter({ hasText: 'x += v[:, 0] * dt' })).toBeVisible()
    await screenshot(page, 'pic-mdx-linked.png')
    await section.getByRole('button', { name: '基准构建' }).click()
    const base = page.frameLocator('iframe[title$="基准"]').first()
    await expect(base.getByText('基准网格', { exact: false })).toBeVisible()
    await expect(base.getByText('目标网格', { exact: false })).toHaveCount(0)
    await section.getByRole('button', { name: '原文与变更' }).click()
    await expect(section.getByText(/export const dimension/)).toBeVisible()
    await expect(section.locator('iframe')).toHaveCount(0)
    await expect(page.getByRole('heading', { name: /data.mjs/ })).toBeVisible()
  } finally { await stop(child) }
})

test('loads packaged interactive MDX using only static files', async ({ page }) => {
  const directory = process.env.MDX_STATIC_SITE
  test.skip(!directory, 'Set MDX_STATIC_SITE to the prebuilt PIC static directory')
  const host = createServer(async (req, res) => {
    const types: Record<string, string> = { '.json': 'application/json', '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css' }
    if (!req.url?.startsWith('/site/') || req.url.includes('..')) { res.writeHead(404).end(); return }
    try {
      const path = join(directory!, req.url.slice(6) || 'index.html')
      res.writeHead(200, { 'content-type': types[extname(path)] }).end(await readFile(path))
    } catch { res.writeHead(404).end() }
  })
  host.listen(0, '127.0.0.1')
  await once(host, 'listening')
  const { port } = host.address() as { port: number }
  const url = 'http://127.0.0.1:' + port + '/site/'
  try {
    const unexpected: string[] = []
    await page.route('**/*', route => {
      if (route.request().url().startsWith(url) && route.request().method() === 'GET') return route.continue()
      unexpected.push(route.request().url())
      return route.abort()
    })
    await page.goto(url)
    const frame = page.frameLocator('iframe[title$="目标"]').first()
    await frame.getByRole('button', { name: '显示坐标' }).click()
    await expect(frame.getByText('示意坐标：x = 1')).toBeVisible()
    expect(unexpected).toEqual([])
    await screenshot(page, 'pic-mdx-static.png')
  } finally { host.close() }
})
