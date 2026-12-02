import { readFile, writeFile, mkdir } from 'node:fs/promises'
import { resolve, dirname, relative, extname, sep } from 'node:path'
import { pathToFileURL } from 'node:url'
import { createRequire } from 'node:module'
import { parse, serialize } from 'parse5'
import { build as bundle } from 'esbuild'

const [root, manifestPath, output, siteConfig] = process.argv.slice(2)
const require = createRequire(resolve(root, 'package.json'))
const resolveProject = name => import(pathToFileURL(require.resolve(name)))
const { build } = await resolveProject('astro')
const { default: mdx } = await resolveProject('@astrojs/mdx')
const { unified } = await resolveProject('@astrojs/markdown-remark')
const { default: remarkMath } = await resolveProject('remark-math')
const { default: rehypeKatex } = await resolveProject('rehype-katex')
const { documents } = JSON.parse(await readFile(manifestPath, 'utf8'))
const sourceDir = resolve(root, '.claristruct-build', 'src')
const dist = resolve(root, '.claristruct-build', 'dist')
await mkdir(resolve(sourceDir, 'pages'), { recursive: true })

const anchors = () => tree => {
  for (const node of tree.children) {
    const line = node.position?.start.line
    if (!line) continue
    if (node.type === 'element') node.properties.dataClaristructLine = line
    if (node.type === 'mdxJsxFlowElement' || node.type === 'mdxFlowExpression') {
      const child = { ...node }
      Object.assign(node, {
        type: 'element', tagName: 'div',
        properties: { dataClaristructLine: line }, children: [child],
      })
    }
  }
}
const config = siteConfig ? (await import(pathToFileURL(resolve(root, siteConfig)))).default : {}
const processor = config.markdown?.processor?.options ?? {}
for (const { path, key } of documents) {
  const page = resolve(sourceDir, 'pages', key + '.astro')
  const document = relative(dirname(page), resolve(root, path)).split(sep).join('/')
  await writeFile(page, `---
import Content from ${JSON.stringify(document)};
import "katex/dist/katex.min.css";
---
<html lang="zh"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"></head>
<body><main><Content /></main></body></html>`)
}
await build({
  ...config,
  root: pathToFileURL(root + sep),
  srcDir: relative(root, sourceDir),
  outDir: relative(root, dist),
  configFile: false,
  base: '/',
  output: 'static',
  adapter: undefined,
  session: false,
  cacheDir: '.claristruct-build/cache',
  vite: { ...config.vite, cacheDir: resolve(root, '.claristruct-build/vite') },
  build: { ...config.build, format: 'directory' },
  integrations: [...(config.integrations ?? []).filter(item => !['@astrojs/mdx', '@astrojs/cloudflare'].includes(item?.name)), mdx()],
  markdown: { ...config.markdown, processor: unified({
    ...processor, remarkPlugins: processor.remarkPlugins ?? [remarkMath],
    rehypePlugins: [...(processor.rehypePlugins ?? [rehypeKatex]), anchors],
  }) },
})

const csp = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; media-src data:; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'"
const bridge = `
const send = (kind, details) => parent.postMessage({claristruct: kind, ...details}, '*')
new ResizeObserver(() => send('size', {height: document.body.getBoundingClientRect().height})).observe(document.body)
document.addEventListener('click', event => {
 const link = event.target.closest?.('a')
 if (link) {
   const href = link.getAttribute('href') || ''
   event.preventDefault()
   if (href.startsWith('#')) document.getElementById(href.slice(1))?.scrollIntoView()
   else send('link', {href, line: Number(link.closest('[data-claristruct-line]')?.dataset.claristructLine)})
   return
 }
 if (event.target.closest?.('button,input,select,textarea,summary,[role=button],[role=slider],[contenteditable]')) return
 const node = event.target.closest?.('[data-claristruct-line]')
 if (node) send('focus', {line: Number(node.dataset.claristructLine)})
})
addEventListener('message', event => {
 if (event.source !== parent) return
 if (event.data?.claristruct === 'marks') {
   const marks = new Map(event.data.lines)
   for (const node of document.querySelectorAll('[data-claristruct-line]')) {
     const mark = marks.get(Number(node.dataset.claristructLine))
     if (mark === 'document' || mark === 'linked' || mark === 'deleted') node.dataset.claristructChange = mark
     else delete node.dataset.claristructChange
   }
   return
 }
 if (event.data?.claristruct !== 'locate') return
 const node = Array.from(document.querySelectorAll('[data-claristruct-line]'))
  .reverse().find(node => Number(node.dataset.claristructLine) <= event.data.line)
 document.querySelector('.claristruct-focus')?.classList.remove('claristruct-focus')
 node?.classList.add('claristruct-focus')
 if (node && event.data.scroll) send('offset', {top: node.getBoundingClientRect().top})
})
`
const styles = `
:root{color-scheme:light dark;--fg:#252622;--muted:#615f55;--box:#e7ebef;--soft:#eeede5;--curve:#1b365d}
@media(prefers-color-scheme:dark){:root{--fg:#e8e6dc;--muted:#b3b0a1;--box:#333d49;--soft:#292b27;--curve:#aec8ef}}
body{margin:0;color:var(--fg);font:15px/1.65 system-ui,sans-serif}
main,body{display:flow-root;overflow-wrap:anywhere}
main > :first-child{margin-top:0}
img,svg,video{max-width:100%;height:auto}
pre,table{max-width:100%;overflow:auto}
table{border-collapse:collapse;display:block} td,th{border:1px solid var(--muted);padding:4px 8px}
a{color:var(--curve)} .katex-display{overflow:auto;overflow-y:hidden}
[data-claristruct-change=document]{background:light-dark(#e6eddf,#303f32)}
[data-claristruct-change=deleted]{background:light-dark(#f1e3de,#493630)}
[data-claristruct-change=linked]{box-shadow:inset 2px 0 var(--curve);padding-inline-start:6px}
[data-claristruct-line].claristruct-focus{outline:1px solid var(--curve);outline-offset:2px;border-radius:4px}
`
const mime = new Map([
  ['.png','image/png'],['.svg','image/svg+xml'],['.jpg','image/jpeg'],['.jpeg','image/jpeg'],
  ['.gif','image/gif'],['.webp','image/webp'],['.avif','image/avif'],
  ['.woff','font/woff'],['.woff2','font/woff2'],['.ttf','font/ttf'],
])
function assetPath(name, directory) {
  if (/^(?:[a-z]+:|\/\/|#)/i.test(name)) return undefined
  const dest = name.startsWith('/') ? resolve(dist, '.' + decodeURIComponent(name.split(/[?#]/)[0]))
    : resolve(directory, decodeURIComponent(name.split(/[?#]/)[0]))
  if (!dest.startsWith(dist + sep)) throw new Error('Generated resource leaves the build directory')
  return dest
}
async function dataUrl(source, directory) {
  if (source.startsWith('data:')) return source
  const path = assetPath(source, directory)
  if (!path) return source
  const type = mime.get(extname(path).toLowerCase())
  if (!type) throw new Error('Unsupported output resource: ' + source)
  return 'data:' + type + ';base64,' + (await readFile(path)).toString('base64')
}
async function cssText(css, directory) {
  const matches = [...css.matchAll(/url\(\s*(['"]?)([^'")]+)\1\s*\)/g)]
  for (const match of matches) css = css.replace(match[0], 'url("' + await dataUrl(match[2], directory) + '")')
  return css
}
function element(name, source) {
  const tag = parse('<' + name + '>' + source.replaceAll('</' + name, '<\\/' + name) + '</' + name + '>')
  return tag.childNodes[0].childNodes[0].childNodes[0]
}
async function prepare(node) {
  for (const child of [...(node.childNodes ?? [])]) {
    const attr = name => child.attrs?.find(item => item.name === name)
    const get = name => attr(name)?.value
    let replacement
    if (child.tagName === 'link' && get('rel') === 'stylesheet') {
      const path = assetPath(get('href'), dist)
      if (path) replacement = element('style', await cssText(await readFile(path, 'utf8'), dirname(path)))
    } else if (child.tagName === 'script' && get('src')) {
      const path = assetPath(get('src'), dist)
      if (path) {
        const result = await bundle({ entryPoints: [path], bundle: true, platform: 'browser', format: 'iife', write: false })
        replacement = element('script', result.outputFiles[0].text)
        if (get('type') === 'module') replacement.attrs.push({ name: 'type', value: 'module' })
      }
    } else if (child.tagName === 'style') {
      for (const text of child.childNodes) if (text.value) text.value = await cssText(text.value, dist)
    } else if (['img','source','video','audio','image','use'].includes(child.tagName)) {
      for (const name of ['src','poster','href','xlink:href']) if (get(name)) attr(name).value = await dataUrl(get(name), dist)
      if (attr('srcset')) child.attrs = child.attrs.filter(item => item.name !== 'srcset')
    }
    if (replacement) node.childNodes[node.childNodes.indexOf(child)] = replacement
    else await prepare(child)
  }
}
await mkdir(output, { recursive: true })
for (const { key } of documents) {
  const page = parse(await readFile(resolve(dist, key, 'index.html'), 'utf8'))
  await prepare(page)
  const html = page.childNodes.find(node => node.tagName === 'html')
  const head = html.childNodes.find(node => node.tagName === 'head')
  const body = html.childNodes.find(node => node.tagName === 'body')
  head.childNodes.unshift(
    { ...element('style', styles), tagName: 'meta', nodeName: 'meta', childNodes: [],
      attrs: [{ name: 'http-equiv', value: 'Content-Security-Policy' }, { name: 'content', value: csp }] },
    element('style', styles),
  )
  body.childNodes.push(element('script', bridge))
  await writeFile(resolve(output, key + '.html'), serialize(page))
}
