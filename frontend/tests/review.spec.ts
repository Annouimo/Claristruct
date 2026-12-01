import { expect, test, type APIRequestContext } from '@playwright/test'
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync, existsSync } from 'node:fs'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join, resolve, extname } from 'node:path'
import type { Action, View } from '../src/review'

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

const view = async (request: APIRequestContext,url: string): Promise<View> => (await request.get(url+'api/review.json')).json()
const send = (request: APIRequestContext,url: string,current: View, data: Action) =>
  request.post(url+'api/review/'+current.token,{data,headers:{origin:new URL(url).origin}})

test('real PIC fixed commits and labelled lecture in an isolated clone', async ({page,request}) => {
  test.skip(!pic, 'Set PIC_PROJECT to a PIC clone containing the fixed commits')
  const dir=mkdtempSync(join(tmpdir(),'claristruct-pic-'))
  const fixture=join(dir,'adapted')
  let app:Awaited<ReturnType<typeof serve>>|undefined
  try {
    const fixed = JSON.parse(cli('read','--project',pic!,'--base',base,'--target',original,'--changes','--no-record','--json'))
    expect(fixed.some((item:{path:string;side:string})=>item.path.endsWith('docs/free-drift.md') && item.side==='target')).toBe(true)
    expect(fixed.some((item:{side:string})=>item.side==='base')).toBe(true)
    execFileSync('python3',[resolve('../scripts/pic-fixture.py'),pic!,fixture])
    app=await serve(fixture,'--base',base,'--read-only')
    const overview=await view(request,app.url)
    expect(overview.model.target).not.toBe(original)
    expect(overview.model.diagnostics.filter(item=>item.level==='error')).toEqual([])
    const repeated=overview.model.foci.filter(focus=>focus.ranges.some(range=>range.path.endsWith('/particles.py')))
    expect(repeated.length).toBeGreaterThan(1)
    expect(repeated[0].obligations.some(id=>repeated[1].obligations.includes(id))).toBe(true)
    await page.goto(app.url)
    await expect(page.locator('math').first()).toBeVisible()
    await expect(page.getByRole('heading',{name:'1D PIC · 无场匀速运动'})).toBeVisible()
    await expect(page.getByRole('region',{name:'递归源码空间'}).locator('.line.hit')).toContainText('x += v[:, 0] * dt')
    await capture(page,'pic-lecture.png')
    await page.getByRole('link',{name:'输入校验',exact:true}).click()
    await expect(page.locator('.line.hit').filter({hasText:'invalid'})).toHaveCount(0)
    await expect(page.locator('.line.hit').filter({hasText:'non-finite particle state'})).toBeVisible()
    await expect(page.locator('.line.hit').filter({hasText:'x += v[:, 0] * dt'})).toBeVisible()
    await expect(page.getByText('当前焦点超出一屏。已保留完整内容，可滚动查看。')).toHaveCount(0)
    await page.getByLabel('动画').uncheck()
    await capture(page,'pic-cross-file.png')
    const active = await page.locator('.unit.active').getAttribute('id')
    await page.locator('.space .fh').first().click()
    await expect(page.getByLabel('跟随正文')).not.toBeChecked()
    await expect(page.locator('.unit.active')).toHaveAttribute('id',active!)
    await page.getByRole('button',{name:'回到正文焦点'}).click()
    await expect(page.getByLabel('跟随正文')).toBeChecked()
    await page.locator('.unit.active').getByRole('button',{name:'下一处待审 ↓'}).click()
    await expect(page.locator('.unit.active')).not.toHaveAttribute('id',active!)
    const overflow=overview.model.foci.find(focus=>focus.estimate>overview.model.budget)
    expect(overflow).toBeDefined()
    const longFocus=overview.model.foci.filter(focus=>focus.estimate>overview.model.budget).sort((a,b)=>b.estimate-a.estimate)[0]
    await page.locator('#focus-'+longFocus.id).getByRole('button').first().click()
    await expect(page.locator('.unit.active')).toHaveAttribute('id','focus-'+longFocus.id)
    await expect(page.getByText('当前焦点超出一屏。已保留完整内容，可滚动查看。')).toBeVisible()
    await capture(page,'pic-explicit-overflow.png')
    expect(git(pic!,'tag','--list','claristruct/reviewed/*')).toBe('')
    expect(git(fixture,'tag','--list','claristruct/reviewed/*')).toBe('')
  } finally {
    if(app) await stop(app.p)
    rmSync(dir,{recursive:true,force:true})
  }
})

test('isolated reviews enforce complete line coverage and inherit only valid progress', async ({page,request})=>{
  const dir=mkdtempSync(join(tmpdir(),'claristruct-review-'))
  let app:Awaited<ReturnType<typeof serve>>|undefined
  try {
    git(dir,'init','-q')
    writeFileSync(join(dir,'a.txt'),'one\nkeep\nthree\nfour\nfive\n')
    writeFileSync(join(dir,'delete.unknown'),'obsolete\n')
    writeFileSync(join(dir,'blob.bin'),Buffer.from([0,1,255]))
    writeFileSync(join(dir,'.claristructignore'),'ignored.txt\n')
    writeFileSync(join(dir,'ignored.txt'),'not initially in scope\n')
    const a=commit(dir,'A')
    app=await serve(dir)
    const first=await view(request,app.url)
    expect(first.model.base).toBeNull()
    expect(first.model.obligations.some(item=>item.path==='blob.bin' && item.side==='metadata')).toBe(true)
    expect(first.model.obligations.some(item=>item.path==='ignored.txt')).toBe(false)
    expect((await send(request,app.url,first,{action:'finish',commit:a})).status()).toBe(409)
    expect((await request.post(app.url+'api/review/'+first.token,{data:{action:'finish',commit:a},headers:{origin:'https://example.invalid'}})).status()).toBe(403)
    await page.goto(app.url)
    await expect(page.getByRole('button',{name:'确认完成',exact:true})).toBeDisabled()
    // Synthetic confirmations are only performed against this temporary repository.
    await send(request,app.url,first,{action:'mark',ids:first.model.obligations.map(item=>item.id),accepted:true})
    await page.reload()
    page.on('dialog',dialog=>dialog.accept())
    await page.getByRole('button',{name:'确认完成',exact:true}).click()
    await expect(page.getByRole('status')).toContainText(a)
    expect(git(dir,'rev-parse','refs/tags/claristruct/reviewed/'+a)).toBe(a)

    writeFileSync(join(dir,'a.txt'),'one\nkeep\nnew at C\nfour\nfive\n')
    rmSync(join(dir,'delete.unknown'))
    const c=commit(dir,'C')
    const interim=await (await send(request,app.url,first,{action:'open',target:c,worktree:false})).json() as View
    expect(interim.model.base).toBe(a)
    expect(interim.model.obligations.some(item=>item.path==='delete.unknown' && item.side==='base')).toBe(true)
    expect((await send(request,app.url,first,{action:'mark',ids:[first.model.obligations[0].id],accepted:true})).status()).toBe(409)
    const confirmed=interim.model.obligations.find(item=>item.text==='new at C')!
    await send(request,app.url,interim,{action:'mark',ids:[confirmed.id],accepted:true})
    writeFileSync(join(dir,'a.txt'),'one\nkeep\nnew at C\nfour\nfive\nnew at D\n')
    writeFileSync(join(dir,'.claristructignore'),'a.txt\n.claristructignore\n')
    const d=commit(dir,'D')
    const final=await (await send(request,app.url,interim,{action:'open',target:d,worktree:false})).json() as View
    expect(final.model.base).toBe(a)
    expect(final.accepted).toContain(confirmed.id)
    expect(final.model.obligations.some(item=>item.text==='new at D')).toBe(true)
    expect(final.model.obligations.some(item=>item.path==='ignored.txt')).toBe(true)
    expect(final.model.obligations.some(item=>item.path==='.claristructignore')).toBe(true)
    expect((await send(request,app.url,final,{action:'finish',commit:d})).status()).toBe(409)
    writeFileSync(join(dir,'a.txt'),'one\nkeep\nworking content\nfour\nfive\n')
    const working=await (await send(request,app.url,final,{action:'open',target:'',worktree:true})).json() as View
    expect(working.model.target).toBeNull()
    expect(working.model.obligations.some(item=>item.text==='working content')).toBe(true)
    expect(working.accepted).not.toContain(confirmed.id)
    expect((await send(request,app.url,working,{action:'finish',commit:d})).status()).toBe(409)
    const target=await (await send(request,app.url,working,{action:'open',target:d,worktree:false})).json() as View
    expect((await send(request,app.url,target,{action:'mark',ids:target.model.obligations.map(item=>item.id),accepted:true})).ok()).toBe(true)
    expect((await send(request,app.url,target,{action:'finish',commit:d})).ok()).toBe(true)
    expect(git(dir,'rev-parse','refs/tags/claristruct/reviewed/'+d)).toBe(d)
  } finally {
    if(app) await stop(app.p)
    rmSync(dir,{recursive:true,force:true})
  }
})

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
    cli('read','--project',dir)
    cli('check','--project',dir)
    const tasks=JSON.parse(cli('self-check','--project',dir))
    const answers=Object.fromEntries(tasks.tasks.map((task:{id:string})=>[task.id,{response:'PRIVATE_HANDOFF',handoff:true}]))
    const body=JSON.stringify({fingerprint:tasks.fingerprint,task_set:tasks.task_set,responses:answers})
    execFileSync(binary,['self-check','--project',dir,'--submit'],{input:body})
    writeFileSync(join(dir,'kernel.py'),'# @label point\ndef calculation():\n    return 2\n')
    expect(()=>execFileSync(binary,['self-check','--project',dir,'--submit'],{input:body,stdio:['pipe','pipe','pipe']})).toThrow()
    const target=commit(dir,'Changed calculation')
    const status=JSON.parse(cli('status','--project',dir,'--target',target))
    expect(status.work_record.check.fingerprint).not.toBe(status.fingerprint)
    app=await serve(dir,'--target',target,'--read-only')
    await page.goto(app.url)
    await page.getByRole('button',{name:'AI 工作概览'}).click()
    await expect(page.getByText('检查已过期')).toBeVisible()
    await expect(page.getByText(/PRIVATE_HANDOFF/)).toBeVisible()
    await capture(page,'ai-stale-record.png')

    cli('build','--project',dir,'--target',target,'--scope','.','--output',output)
    const exported=readFileSync(join(output,'api','review.json'),'utf8')
    expect(exported).not.toContain('PRIVATE_HANDOFF')
    expect(exported).not.toContain(record)
    expect(JSON.parse(exported).model.base).toBeNull()
    host.listen(0,'127.0.0.1')
    await once(host,'listening')
    const address='http://127.0.0.1:'+(host.address() as {port:number}).port+'/site/'
    const requests:string[]=[]
    page.on('request',r=>requests.push(r.method()+' '+r.url()))
    await page.goto(address)
    await expect(page.getByText('静态阅读')).toBeVisible()
    await expect(page.getByRole('link',{name:'formula'})).toBeVisible()
    await expect(page.getByRole('button',{name:'确认完成',exact:true})).toHaveCount(0)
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
