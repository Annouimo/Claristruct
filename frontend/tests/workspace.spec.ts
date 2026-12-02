import { expect, test } from '@playwright/test'
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { createServer } from 'node:http'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { extname, join, resolve } from 'node:path'
import type { FilePayload, View } from '../src/reader'

const binary = process.env.CLARISTRUCT_BIN || resolve('../target/debug/claristruct')
const latest = process.env.PIC_LATEST_FIXTURE
const reference = process.env.PIC_REVIEW_FIXTURE
const interactive = process.env.PIC_WORKSPACE_FIXTURE
const evidence = process.env.CLARISTRUCT_EVIDENCE
type Fixture = {project:string; base:string; target:string}

function git(path:string,...args:string[]) {
  return execFileSync('git',['-C',path,...args],{encoding:'utf8'}).trim()
}
function commit(root:string, subject:string) {
  git(root,'add','-A')
  git(root,'-c','user.name=Fixture','-c','user.email=fixture@example.invalid','commit','-qm',subject)
  return git(root,'rev-parse','HEAD')
}
function serve(fixture:Fixture) {
  return new Promise<{child:ChildProcess;url:string}>((ready,reject) => {
    const child = spawn(binary,['serve','--project',fixture.project,'--base',fixture.base,'--target',fixture.target,'--port','0'])
    const errors:string[] = []
    child.stderr?.on('data', chunk => errors.push(String(chunk)))
    child.once('error',reject)
    child.once('exit',code => reject(new Error('Server exited: '+code+': '+errors.join(''))))
    createInterface({input:child.stdout!}).on('line',url => { if (url.startsWith('http://')) ready({child,url}) })
  })
}
async function stop(child:ChildProcess) {
  if (child.exitCode !== null) return
  child.kill()
  await once(child,'exit')
}
const fixture = (path:string) => JSON.parse(readFileSync(path,'utf8')) as Fixture

test('plain Git repository opens lazy files, searches scope and compares deleted content', async ({page,request}) => {
  const project = mkdtempSync(join(tmpdir(),'claristruct-repository-'))
  let running:Awaited<ReturnType<typeof serve>>|undefined
  try {
    git(project,'init','-q')
    writeFileSync(join(project,'.claristructignore'),'secret.txt\n')
    writeFileSync(join(project,'secret.txt'),'PRIVATE_SENTINEL')
    writeFileSync(join(project,'README.md'),'# Guide\n\n$x=1$\n\n| Field | Result |\n| --- | --- |\n| x | 1 |\n\n[Source](code.py)\n')
    writeFileSync(join(project,'code.py'),'def answer():\n    return "needle AAA and BBB"\n')
    writeFileSync(join(project,'deleted.txt'),'OLD REMOVED')
    const base = commit(project,'Original')
    writeFileSync(join(project,'code.py'),'def answer():\n    return "needle XXX and YYY"\n')
    rmSync(join(project,'deleted.txt'))
    const target = commit(project,'Compare')
    writeFileSync(join(project,'code.py'),'UNCOMMITTED_SENTINEL')
    running = await serve({project,base,target})
    const view = await (await request.get(running.url+'api/reader.json')).json() as View
    expect(view.model.workspace.schema).toBeNull()
    expect(JSON.stringify(view)).not.toMatch(/PRIVATE_SENTINEL|UNCOMMITTED_SENTINEL|needle XXX/)
    const fetched = new Set<string>()
    page.on('request', req => { if(req.url().includes('/api/files/')) fetched.add(req.url()) })
    await page.goto(running.url)
    const tree = page.getByRole('navigation',{name:'仓库文件树'})
    await expect(tree.getByRole('button',{name:'README.md',exact:true})).toBeVisible()
    expect(fetched.size).toBe(0)
    await tree.getByRole('button',{name:'README.md',exact:true}).click()
    await expect(page.locator('.repository-tab-page:visible math')).toBeVisible()
    await expect(page.locator('.repository-tab-page:visible table')).toContainText('Result')
    expect(fetched.size).toBe(1)
    await page.getByRole('link',{name:'Source',exact:true}).click()
    await expect(page.locator('.repository-tab-page:visible .hljs-keyword').first()).toBeVisible()
    expect(fetched.size).toBe(2)
    await page.getByRole('button',{name:'比较',exact:true}).click()
    await expect(page.locator('.repository-tab-page:visible .diff-add .edited')).toHaveText(['XXX','YYY'])
    await expect(page.locator('.repository-tab-page:visible .diff-remove .edited')).toHaveText(['AAA','BBB'])
    await page.getByRole('button',{name:'查看基准',exact:true}).click()
    await tree.getByRole('button',{name:'deleted.txt',exact:true}).click()
    await expect(page.locator('.repository-tab-page:visible .code-window')).toContainText('OLD REMOVED')
    await page.getByRole('button',{name:'返回目标',exact:true}).click()
    await expect(page.getByText('当前快照没有此文件。')).toBeVisible()
    const search = page.getByRole('textbox',{name:'查找路径'})
    await search.fill('needle')
    await page.getByRole('button',{name:'搜索内容'}).click()
    await expect(page.getByRole('navigation',{name:'搜索结果'})).toContainText('code.py:2')
    expect(JSON.stringify(view.model.files)).not.toContain('secret.txt')
  } finally {
    if (running) await stop(running.child)
    rmSync(project,{recursive:true,force:true})
  }
})

test('real PIC opens particle implementation in another pane and keeps the knowledge tab', async ({page,request,context}) => {
  test.skip(!latest,'Set PIC_LATEST_FIXTURE to the fixed real migration comparison')
  const input = fixture(latest!)
  const running = await serve(input)
  try {
    const view = await (await request.get(running.url+'api/reader.json')).json() as View
    await page.goto(running.url+'#kind=folder&path=particles%2Fstate&side=target')
    const first = page.getByRole('region',{name:'阅读栏 1'})
    await expect(first.getByRole('heading',{name:'状态表示',exact:true})).toBeVisible()
    await expect(first.getByRole('heading',{name:'具体设计',exact:true})).toBeVisible()
    const source = first.locator('.linked-source').filter({hasText:'Particles.weights'})
    await source.locator('summary').click()
    await expect(source.locator('.hljs-keyword').first()).toBeVisible()
    await first.getByRole('button',{name:'另一栏',exact:true}).first().click()
    const second = page.getByRole('region',{name:'阅读栏 2'})
    await expect(second.locator('.code-line.located')).toBeVisible()
    await expect(second.getByRole('heading',{name:'相关知识'})).toBeVisible()
    await expect(first.getByRole('heading',{name:'状态表示',exact:true})).toBeVisible()
    const handle = page.getByRole('separator',{name:'调整分栏宽度'})
    await handle.focus()
    await page.keyboard.press('ArrowRight')
    await expect(handle).toHaveAttribute('aria-valuenow','55')
    await context.grantPermissions(['clipboard-read','clipboard-write'])
    await second.getByRole('button',{name:'复制阅读位置',exact:true}).click()
    expect(await page.evaluate(() => navigator.clipboard.readText())).toContain(view.model.target!)
    await expect(first.locator('.linked-source').first()).toHaveAttribute('open','')
    await page.setViewportSize({width:1024,height:768})
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(1024)
    if (evidence) await page.screenshot({path:join(evidence,'pic-repository-split.png')})
    await page.emulateMedia({colorScheme:'dark'})
    await page.getByRole('button',{name:'查看基准',exact:true}).click()
    await expect(page.locator('.repository-status')).toContainText(view.model.base!.slice(0,8))
    await expect(first.getByRole('heading',{name:'状态表示',exact:true})).toBeVisible()
    if (evidence) await page.screenshot({path:join(evidence,'pic-repository-base-dark.png')})
    await page.setViewportSize({width:768,height:1024})
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(768)
    if (evidence) await page.screenshot({path:join(evidence,'pic-repository-portrait.png')})
    await page.setViewportSize({width:1366,height:900})
    await second.getByRole('button',{name:/状态表示.*implementation/}).first().click()
    await expect(second.getByRole('heading',{name:'状态表示',exact:true})).toBeVisible()
    await second.getByRole('button',{name:'大纲',exact:true}).click()
    await expect(second.getByRole('button',{name:'具体设计',exact:true})).toBeVisible()
  } finally { await stop(running.child) }
})

test('same real PIC record comparison keeps the five unchanged designs', async ({page,request}) => {
  test.skip(!reference,'Set PIC_REVIEW_FIXTURE to the fixed record append comparison')
  const running = await serve(fixture(reference!))
  try {
    const view = await (await request.get(running.url+'api/reader.json')).json() as View
    const item = view.model.files.find(file => file.path === 'particles/state/particles.py')!
    const loaded = await (await request.get(running.url+'api/files/'+item.key+'.json')).json() as FilePayload
    expect(loaded.file.before).toBe(loaded.file.after)
    await page.goto(running.url+'#kind=folder&path=particles&side=target')
    await expect(page.getByRole('heading',{name:'粒子',exact:true})).toBeVisible()
    await expect(page.locator('.repository-field.added').filter({hasText:'add(x, v)'})).toHaveCount(1)
    const existing = Object.entries(view.model.item_comparisons?.target?.particles ?? {}).filter(([key]) => /^\["design","[0-4]"\]$/.test(key))
    expect(existing.map(([,value]) => value.status)).toEqual(Array(5).fill('equal'))
  } finally { await stop(running.child) }
})

test('packaged MDX reads independently under an HTTP subpath', async ({page}) => {
  const directory = process.env.WORKSPACE_STATIC_SITE
  test.skip(!directory || !interactive,'Set the built interactive fixture')
  const host = createServer(async (req,res) => {
    if (!req.url?.startsWith('/site/') || req.url.includes('..')) { res.writeHead(404).end(); return }
    const path = join(directory!,req.url.slice(6) || 'index.html')
    const mime:Record<string,string> = {'.html':'text/html','.js':'text/javascript','.css':'text/css','.json':'application/json'}
    try { res.writeHead(200,{'content-type':mime[extname(path)] ?? 'text/plain'}).end(await readFile(path)) }
    catch { res.writeHead(404).end() }
  })
  host.listen(0,'127.0.0.1')
  await once(host,'listening')
  const root = 'http://127.0.0.1:'+(host.address() as {port:number}).port+'/site/'
  try {
    const errors:string[] = []
    await page.route('**/*',route => {
      if (route.request().method() === 'GET' && route.request().url().startsWith(root)) return route.continue()
      errors.push(route.request().url()); return route.abort()
    })
    await page.goto(root)
    await page.getByRole('textbox',{name:'查找路径'}).fill('reading-example.mdx')
    await page.getByRole('navigation',{name:'搜索结果'}).getByRole('button',{name:/reading-example.mdx/}).click()
    await page.getByRole('button',{name:'打开已构建交互'}).click()
    const frame = page.frameLocator('iframe[title="reading-example.mdx"]')
    await frame.getByText('查看工作区说明').click()
    await expect(frame.getByText('实际实现和测试保留在原项目文件中。')).toBeVisible()
    expect(await frame.locator('body').evaluate(() => {
      try { return Boolean(parent.document.body) } catch { return false }
    })).toBe(false)
    expect(errors).toEqual([])
  } finally { host.close() }
})
