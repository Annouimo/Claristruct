import { expect, test, type APIRequestContext } from '@playwright/test'
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync, existsSync } from 'node:fs'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join, resolve, extname } from 'node:path'
import type { View } from '../src/reader'

const binary = process.env.CLARISTRUCT_BIN || resolve('../target/debug/claristruct')
const pic = process.env.PIC_PROJECT
const evidence = process.env.CLARISTRUCT_EVIDENCE
const base = 'c4ff41a08a996b140e131190b313508b04611a46'
const original = '706ed1b2d616d074146ad3e925bb39bdb7388a3b'
const record = '.claristruct/review.json'
const git = (path: string, ...args: string[]) => execFileSync('git', ['-C', path, ...args], { encoding:'utf8' }).trim()
const cli = (...args: string[]) => execFileSync(binary, args, { encoding:'utf8' })
const capture = async (page: import('@playwright/test').Page, file: string) => { if (evidence) await page.screenshot({path:join(evidence,file)}) }

function commit(path: string, message: string) {
  git(path,'add','--all')
  git(path,'-c','user.name=Fixture','-c','user.email=fixture@example.invalid','commit','-qm',message)
  return git(path,'rev-parse','HEAD')
}

async function serve(path: string, ...flags: string[]) {
  const p = spawn(binary,['serve','--project',path,'--port','0', ...flags])
  const url = await new Promise<string>((ready, reject) => {
    p.stderr.on('data', data => reject(new Error(String(data))))
    p.on('error',reject)
    p.once('exit', code => reject(new Error('server exited: '+code)))
    createInterface({input:p.stdout}).on('line',line => {if(line.startsWith('http://')) ready(line)})
  })
  return {p,url}
}

async function stop(p: ChildProcess) {
  if (p.exitCode !== null || p.signalCode !== null) return
  p.kill()
  await once(p,'exit')
}

const view = async (request: APIRequestContext,url: string): Promise<View> => (await request.get(url+'api/reader.json')).json()
const send = (request: APIRequestContext,url: string,current: View, data: object) =>
  request.post(url+'api/reader/'+current.token,{data,headers:{origin:new URL(url).origin}})

test('AI work evidence ages on actual edits and private data stays out of static output',async({page})=>{
  const outer=mkdtempSync(join(tmpdir(),'claristruct-ai-'))
  const dir=join(outer,'repo')
  const output=join(outer,'site')
  mkdirSync(dir)
  let app:Awaited<ReturnType<typeof serve>>|undefined
  const host=createServer((req,res)=>{
    const path=req.url?.startsWith('/site/') && !req.url.includes('..') ? join(outer,req.url==='/site/'?'/site/index.html':req.url):''
    if(!path || !existsSync(path)){res.writeHead(404).end();return}
    const mime:Record<string,string>={'.html':'text/html','.js':'text/javascript','.css':'text/css','.json':'application/json'}
    res.writeHead(200,{'content-type':mime[extname(path)]??'application/octet-stream'}).end(readFileSync(path))
  })
  try {
    git(dir,'init','-q')
    cli('init','--project',dir,'--agents')
    mkdirSync(join(dir,'docs'))
    writeFileSync(join(dir,'docs/design.md'),'# Lecture\n\nSee [formula][ref].\n\n[ref]: ../kernel.py#point\n')
    writeFileSync(join(dir,'kernel.py'),'# @label point\ndef calculation():\n    return 1\n')
    writeFileSync(join(dir,'claristruct.toml'),'documents = ["docs/design.md"]\n')
    commit(dir,'Initial')
    cli('read','--project',dir,'--record')
    cli('check','--project',dir,'--record')
    const tasks=JSON.parse(cli('self-check','--project',dir))
    const answers=Object.fromEntries(tasks.tasks.map((task:{id:string})=>[task.id,{response:'PRIVATE_HANDOFF',handoff:true}]))
    const body=JSON.stringify({fingerprint:tasks.fingerprint,task_set:tasks.task_set,responses:answers})
    execFileSync(binary,['self-check','--project',dir,'--submit'],{input:body})
    writeFileSync(join(dir,'kernel.py'),'# @label point\ndef calculation():\n    return 2\n')
    expect(()=>execFileSync(binary,['self-check','--project',dir,'--submit'],{input:body,stdio:['pipe','pipe','pipe']})).toThrow()
    const target=commit(dir,'Changed calculation')
    const status=JSON.parse(cli('status','--project',dir,'--target',target))
    expect(status.work_record.check.fingerprint).not.toBe(status.fingerprint)
    cli('build','--project',dir,'--target',target,'--scope','.','--output',output)
    const exported=readFileSync(join(output,'api','reader.json'),'utf8')
    expect(exported).not.toContain('PRIVATE_HANDOFF')
    expect(exported).not.toContain(record)
    expect(JSON.parse(exported).model.base).toBeNull()
    host.listen(0,'127.0.0.1')
    await once(host,'listening')
    const address='http://127.0.0.1:'+(host.address() as {port:number}).port+'/site/'
    const requests:string[]=[]
    page.on('request',r=>requests.push(r.method()+' '+r.url()))
    await page.goto(address)
    await expect(page.getByText(/静态快照/)).toBeVisible()
    await expect(page.getByRole('link',{name:'formula'})).toBeVisible()
    await page.getByRole('link',{name:'formula'}).click()
    await expect(page.locator('.code-line .hljs-keyword').filter({hasText:'def'})).toBeVisible()
    expect(requests.some(request=>request.includes('launcher'))).toBe(false)
    await page.getByRole('button',{name:'完整 Diff',exact:true}).click()
    await expect(page.locator('.raw-diff')).toContainText('kernel.py')
    expect(requests.every(request=>request.startsWith('GET '+address))).toBe(true)
    await capture(page,'static-site.png')
  }finally{
    if(app) await stop(app.p)
    if(host.listening) await new Promise<void>((resolve,reject)=>host.close(error=>error?reject(error):resolve()))
    rmSync(outer,{recursive:true,force:true})
  }
})

test('duplicate, unused, unresolved and escaping source links are reported',()=>{
  const dir=mkdtempSync(join(tmpdir(),'claristruct-labels-'))
  try {
    git(dir,'init','-q')
    writeFileSync(join(dir,'doc.md'),'# Labels\n\n[duplicate](source.py#dup) [escape](../source.py#missing) [unresolved](source.py#absent)\n')
    writeFileSync(join(dir,'source.py'),'# @label dup\na=1\n# @label dup\nb=2\n# @label unused\nc=3\n# @begin missing-end\nd=4\n')
    commit(dir,'Invalid labels')
    let report=''
    try {cli('check','--project',dir,'--target','HEAD','--no-record','--json')}
    catch(error){report=String((error as {stdout:string}).stdout)}
    expect(report).toContain('Duplicate label dup')
    expect(report).toContain('Source label is unused')
    expect(report).toContain('Unclosed range')
    expect(report).toContain('../source.py#missing')
    expect(report).toContain('source.py#absent')
  } finally {rmSync(dir,{recursive:true,force:true})}
})

test('launcher isolates workspace selection, diagnostics, approval and persisted recents', async ({page,request}) => {
  const folder=mkdtempSync(join(tmpdir(),'claristruct-launcher-'))
  const repo=join(folder,'private-project-name')
  mkdirSync(repo)
  git(repo,'init','-q')
  writeFileSync(join(repo,'README.md'),'# Launcher fixture\n')
  writeFileSync(join(repo,'AGENTS.md'),'# Keep user constraints\n')
  commit(repo,'Initial')
  const child=spawn(binary,['launcher','--no-browser','--port','0'],{env:{...process.env,XDG_CONFIG_HOME:join(folder,'preferences'),APPDATA:join(folder,'preferences')}})
  try {
    const url=await new Promise<string>((resolve,reject)=>{
      child.once('error',reject)
      child.once('exit',code=>reject(new Error('launcher exit '+code)))
      createInterface({input:child.stdout}).on('line',line=>{ if(line.startsWith('http://')) resolve(line) })
    })
    await page.goto(url)
    await expect(page.getByRole('heading',{name:'Claristruct',exact:true})).toBeVisible()
    expect((await request.get(url+'api/reader.json')).status()).toBe(404)
    const before=await (await request.get(url+'api/launcher.json')).json()
    const command=(token:string,data:object,origin=new URL(url).origin) => request.post(url+'api/launcher/'+token,{data,headers:{origin}})
    expect((await command(before.token,{action:'select',path:repo},'https://other.invalid')).status()).toBe(403)
    expect((await command(before.token,{action:'select',path:'README.md'})).status()).toBe(409)
    await page.getByRole('button',{name:'运行诊断'}).click()
    await expect(page.getByText('Optional LSP integration is not enabled',{exact:false})).toBeVisible()
    const diagnostic=await (await command(before.token,{action:'doctor',project:false})).json()
    expect(JSON.stringify(diagnostic)).not.toContain(folder)
    await page.getByLabel('仓库路径').fill(repo)
    await page.getByRole('button',{name:'打开仓库'}).click()
    await expect(page.getByRole('button',{name:'启动首页',exact:true})).toBeVisible()
    expect((await command(before.token,{action:'doctor',project:true})).status()).toBe(409)
    expect(existsSync(join(repo,'claristruct.toml'))).toBe(false)
    await page.getByRole('button',{name:'启动首页',exact:true}).click()
    const current=await (await request.get(url+'api/launcher.json')).json()
    expect(current.recent).toContain(repo)
    await page.getByLabel('初始化时接入 AI 工作流').check()
    await page.getByRole('button',{name:'初始化预览'}).click()
    await expect(page.getByText('claristruct.toml',{exact:true})).toBeVisible()
    expect(existsSync(join(repo,'claristruct.toml'))).toBe(false)
    await page.getByRole('button',{name:'确认写入预览'}).click()
    await expect(page.getByText('已应用预览中的文件变更')).toBeVisible()
    const agents=readFileSync(join(repo,'AGENTS.md'),'utf8')
    expect(agents).toContain('# Keep user constraints')
    expect(agents).toContain('claristruct guide --agent')
    const unchanged=await (await command(current.token,{action:'plan',operation:'init',agent:true})).json()
    expect(unchanged.changes).toEqual([])
    const removal=await (await command(current.token,{action:'plan',operation:'remove',agent:false})).json()
    writeFileSync(join(repo,'AGENTS.md'),agents+'\nExtra user rule\n')
    expect((await command(current.token,{action:'apply',operation:'remove',agent:false,approval:removal.approval})).status()).toBe(409)
    expect(readFileSync(join(repo,'AGENTS.md'),'utf8')).toContain('Extra user rule')
    const other=join(folder,'second-project')
    mkdirSync(other)
    git(other,'init','-q')
    writeFileSync(join(other,'second.txt'),'Second checkout\n')
    commit(other,'Second')
    const firstReview=await view(request,url)
    const switched=await (await command(current.token,{action:'select',path:other})).json()
    expect(switched.project).toBe(other)
    expect(switched.recent).toEqual([other,repo])
    expect((await send(request,url,firstReview,{action:'inspect'})).status()).toBe(409)
    await page.reload()
    await expect(page.getByRole('button',{name:other,exact:true})).toBeVisible()
    await capture(page,'launcher.png')
    page.on('dialog',dialog=>dialog.accept())
    await page.getByRole('button',{name:'退出服务'}).click()
    await expect(page.getByText('服务已退出，可关闭此页。')).toBeVisible()
  } finally {
    await stop(child)
    rmSync(folder,{recursive:true,force:true})
  }
})


function coverage(data: View) {
  const accessible = new Set(data.model.foci.flatMap(item => item.changes))
  expect([...accessible].sort()).toEqual(data.model.changes.map(change => change.id).sort())
}

test('real PIC historical changes and linear lecture on a separate labelled checkout', async ({ page, request, context }) => {
  test.skip(!pic, 'Set PIC_PROJECT to a checkout containing the fixed commits')
  const dir = mkdtempSync(join(tmpdir(), 'claristruct-pic-'))
  const fixture = join(dir, 'adapted')
  let app: Awaited<ReturnType<typeof serve>> | undefined
  try {
    const originalChanges = JSON.parse(cli('read', '--project', pic!, '--base', base, '--target', original, '--changes', '--json'))
    expect(originalChanges.filter((item: { side: string }) => item.side === 'base')).toHaveLength(13)
    expect(originalChanges.filter((item: { side: string }) => item.side === 'target')).toHaveLength(57)
    execFileSync('python3', [resolve('../scripts/pic-fixture.py'), pic!, fixture])
    app = await serve(fixture, '--base', base, '--target', 'HEAD')
    const data = await view(request, app.url)
    coverage(data)
    expect(data.model.diagnostics.filter(item => item.level === 'error')).toEqual([])
    const linked = data.model.foci.find(item => new Set(item.ranges.map(range => range.path)).size > 1)!
    expect(linked).toBeDefined()
    await page.goto(app.url)
    await expect(page.getByRole('heading', { name: '1D PIC · 无场匀速运动' })).toBeVisible()
    await expect(page.locator('math').first()).toBeVisible()
    const passage = page.locator('#focus-' + linked.id)
    await passage.locator('.passage-select').click()
    await expect(passage).toHaveClass(/selected/)
    const implementation = page.getByRole('region', { name: '关联实现' })
    expect(await implementation.locator('.source-file').count()).toBeGreaterThan(1)
    await expect(implementation.locator('.code-line').filter({ hasText: 'x += v[:, 0] * dt' })).toBeVisible()
    await expect(implementation.getByText(/@label|@begin|@end/)).toHaveCount(0)
    const pane = page.getByRole('region', { name: '知识正文' })
    await pane.evaluate(element => { element.scrollTop += 150 })
    await expect(passage).toHaveClass(/selected/)
    await passage.scrollIntoViewIfNeeded()
    await page.getByRole('button', { name: '展开全部局部知识' }).click()
    expect(await page.locator('.knowledge-note').count()).toBeGreaterThan(0)
    await page.getByRole('button', { name: '恢复局部知识折叠' }).click()
    await implementation.getByLabel('原始源码').check()
    await implementation.getByLabel('完整文件').check()
    await expect(implementation.getByText(/@label|@begin|@end/).first()).toBeVisible()
    await implementation.getByLabel('原始源码').uncheck()
    await implementation.getByLabel('完整文件').uncheck()
    await capture(page, 'pic-reader-light.png')
    await page.emulateMedia({ colorScheme: 'dark' })
    await capture(page, 'pic-reader-dark.png')
    await page.emulateMedia({ colorScheme: 'light' })
    await context.grantPermissions(['clipboard-read', 'clipboard-write'])
    await implementation.getByRole('button', { name: '复制引用' }).click()
    const reference = await page.evaluate(() => navigator.clipboard.readText())
    expect(reference).toContain(base)
    expect(reference).toContain(linked.document)
    await implementation.getByRole('button', { name: /工程全景/ }).click()
    const overview = page.getByRole('navigation', { name: '工程全景' })
    await overview.locator('.overview-path button').filter({ hasText: 'particles.py' }).first().click()
    await expect(passage).toHaveClass(/selected/)
    await expect(implementation.getByText('源码探索', { exact: true })).toBeVisible()
    await implementation.getByRole('button', { name: '返回关联实现' }).click()
    await expect(passage).toHaveClass(/selected/)
    await implementation.getByRole('button', { name: '完整 Diff' }).click()
    await expect(implementation.locator('.raw-diff')).toContainText('diff --git')
    await implementation.getByRole('button', { name: '返回关联实现' }).click()
    await page.getByLabel('目标版本').fill(original)
    await page.getByRole('button', { name: '比较', exact: true }).click()
    await expect.poll(async () => (await view(request, app!.url)).model.target).toBe(original)
    await expect(page.locator('.project-name')).toBeVisible()
    await page.getByRole('button', { name: '下一处变更' }).click()
    await expect(page.locator('.selected[data-change="true"]')).toHaveCount(1)
    await page.setViewportSize({ width: 390, height: 844 })
    await page.getByRole('button', { name: '关联实现', exact: true }).click()
    await expect(implementation).toBeVisible()
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390)
    await capture(page, 'pic-reader-mobile.png')
  } finally {
    if (app) await stop(app.p)
    rmSync(dir, { recursive: true, force: true })
  }
})

test('compares worktree, historic and empty snapshots with complete deletion and metadata visibility', async ({ page, request }) => {
  const dir = mkdtempSync(join(tmpdir(), 'claristruct-compare-'))
  let app: Awaited<ReturnType<typeof serve>> | undefined
  try {
    git(dir, 'init', '-q', '-b', 'main')
    writeFileSync(join(dir, 'README.md'), '# Lecture\n\nUnchanged introduction\n\nAn old plain sentence.\n\n$$x = 1$$\n')
    writeFileSync(join(dir, 'old.unknown'), 'deleted content\n')
    writeFileSync(join(dir, 'rename.data'), 'same file\n')
    writeFileSync(join(dir, 'code.py'), 'def lookup():\n    """Contract."""\n    return "old λ"\n')
    const first = commit(dir, 'Initial')
    git(dir, 'switch', '-qc', 'topic')
    writeFileSync(join(dir, 'README.md'), '# Lecture\n\nUnchanged introduction\n\nAn updated plain sentence.\n\n$$x = 2$$\n')
    writeFileSync(join(dir, 'code.py'), 'def lookup():\n    """Contract."""\n    return "new λ"\n')
    writeFileSync(join(dir, 'blob.bin'), Buffer.from([0, 1, 2]))
    writeFileSync(join(dir, 'empty'), '')
    git(dir, 'rm', 'old.unknown')
    git(dir, 'mv', 'rename.data', 'renamed.data')
    const latest = commit(dir, 'Document, code, and rename')
    writeFileSync(join(dir, 'scratch.txt'), 'staged version\n')
    git(dir, 'add', 'scratch.txt')
    writeFileSync(join(dir, 'scratch.txt'), 'working version\n')
    writeFileSync(join(dir, 'untracked.txt'), 'untracked text\n')
    writeFileSync(join(dir, '.git', 'claristruct-progress.json'), 'LEGACY DATA')
    git(dir, 'tag', 'claristruct/reviewed/' + first, first)
    app = await serve(dir)
    await page.goto(app.url)
    const initial = await view(request, app.url)
    coverage(initial)
    expect(initial.model.base).toBe(first)
    expect(initial.model.target).toBeNull()
    expect(initial.model.base_strategy).toBe('main-merge-base')
    expect(initial.model.changes.map(item => item.text)).toContain('working version')
    expect(initial.model.changes.map(item => item.text)).toContain('untracked text')
    expect(initial.model.changes.find(item => item.path === 'blob.bin')?.side).toBe('metadata')
    expect(initial.model.changes.find(item => item.path === 'empty')?.side).toBe('metadata')
    await expect(page.getByText('Unchanged introduction')).toBeVisible()
    await expect(page.locator('.document-edit mark').filter({ hasText: 'update' })).toBeVisible()
    await expect(page.locator('.deletion math')).toBeVisible()
    await expect(page.locator('.document-edit:not(.deletion) math')).toBeVisible()
    const plain = page.locator('article').filter({ hasText: 'An updated plain sentence.' })
    await plain.locator('.passage-select').click()
    await expect(page.getByText('此段暂无关联实现。')).toBeVisible()
    await page.locator('.index-file').filter({ has: page.getByRole('heading', { name: 'code.py', exact: true }) }).getByRole('button', { name: '+3 −3' }).click()
    await expect(page.locator('.diff-remove[data-line="3"] code')).toContainText('old λ')
    await expect(page.locator('.diff-add[data-line="3"] code')).toContainText('new λ')
    await expect(page.locator('.diff-add[data-line="3"] .hljs-string.edited')).toHaveText('new')
    await expect(page.getByRole('complementary', { name: '局部知识' }).getByText(/Contract/)).toBeVisible()
    await expect(page.locator('.code-line').filter({ hasText: 'Contract.' })).toHaveCount(0)
    await page.getByLabel('完整文件').check()
    await expect(page.locator('.code-line[data-side="target"][data-line="1"] .symbol')).toHaveText('lookup')
    await page.locator('.symbol').filter({ hasText: 'lookup' }).click()
    await expect(page.getByText('源码探索', { exact: true })).toBeVisible()
    await expect(page.locator('.code-line.diff-add')).toHaveCount(0)
    await page.getByRole('button', { name: '返回关联实现' }).click()
    await expect(page.locator('.code-line.diff-add')).toHaveCount(1)
    writeFileSync(join(dir, 'untracked.txt'), 'changed after snapshot\n')
    await page.getByRole('button', { name: '检查快照' }).click()
    await expect(page.getByText(/当前显示上一次快照/)).toBeVisible()
    await page.getByRole('button', { name: '刷新快照' }).click()
    await expect.poll(async () => (await view(request, app!.url)).model.changes.some(item => item.text === 'changed after snapshot')).toBe(true)
    await page.getByLabel('目标版本').fill('HEAD')
    await page.getByRole('button', { name: '比较', exact: true }).click()
    await expect.poll(async () => (await view(request, app!.url)).model.target).toBe(latest)
    const historical = await view(request, app.url)
    coverage(historical)
    expect(historical.model.renames).toContainEqual(['rename.data', 'renamed.data'])
    expect((await send(request, app.url, initial, { action: 'inspect' })).status()).toBe(409)
    expect((await send(request, app.url, historical, { action: 'finish', commit: latest })).status()).toBe(422)
    await page.getByRole('button', { name: '完整 Diff' }).click()
    await expect(page.locator('.raw-diff')).toContainText('rename from rename.data')
    await page.getByLabel('基准版本').fill('empty')
    await page.getByRole('button', { name: '比较', exact: true }).click()
    await expect.poll(async () => (await view(request, app!.url)).model.base).toBeNull()
    const fromEmpty = await view(request, app.url)
    coverage(fromEmpty)
    expect(fromEmpty.model.changes.every(item => item.side !== 'base')).toBe(true)
    await page.getByLabel('基准版本').fill('HEAD')
    await page.getByRole('button', { name: '比较', exact: true }).click()
    await expect(page.getByText(/当前比较范围没有变更/)).toBeVisible()
    await expect(page.getByText('Unchanged introduction')).toBeVisible()
    expect(readFileSync(join(dir, '.git', 'claristruct-progress.json'), 'utf8')).toBe('LEGACY DATA')
    expect(git(dir, 'tag', '--list')).toBe('claristruct/reviewed/' + first)
  } finally {
    if (app) await stop(app.p)
    rmSync(dir, { recursive: true, force: true })
  }
})
