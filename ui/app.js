/*
 * [INPUT]: Tauri 命令、资源编辑、Agent 面板、资源浏览器、分件检视器与三维视口
 * [OUTPUT]: 资源切换、当前选择交接、导出和编辑后重新定位
 * [POS]: 前端状态管理
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import { installTransfer } from './transfer/menu.js'
import { restoreSelection } from './agent/restore.js'
import { createAgentPanel } from './agent/panel.js'
import { createViewport } from './viewport.js'
import { exportScene } from './scene/export.js'
import { createLibrary } from './resources/library.js'
import { openChecks } from './resources/checks.js'
import { createMeshInspector } from './meshes/inspector.js'
import { createBrowser } from './workbench/browser.js'
import { createStage } from './workbench/stage.js'

const icons = {
  agent: 'M4 5h16v14H4zM8 9l3 3-3 3m5 0h3',
  cube: 'M12 2 3 7v10l9 5 9-5V7L12 2Zm0 10L3 7m9 5 9-5m-9 5v10M7.5 4.5l9 5',
  camera: 'M3 7h4l2-3h6l2 3h4v13H3ZM16 13a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z',
  picture: 'M3 4h18v16H3ZM3 16l5-5 3 3 4-5 6 7M9 8h1',
  ball: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM5 16c3 2 11-3 13-9M10 9l2-2',
  search: 'M18 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0Zm-2 5 5 6',
  folder: 'M2 6h8l2 3h10v11H2ZM2 6V4h8l2 2h8v3',
  game: 'M3 4h18v13H3Zm9 13v4m-5 0h10',
  grid: 'M3 3h18v18H3Zm0 6h18M3 15h18M9 3v18m6-18v18',
  reload: 'M20 4v6h-6m6 0a8 8 0 1 0 0 5',
  frame: 'M3 9V3h6m6 0h6v6m0 6v6h-6m-6 0H3v-6',
}
const icon = (k) =>
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linejoin="round" stroke-linecap="round"><path d="' +
  icons[k] +
  '"/></svg>'
const $ = (id) => document.getElementById(id)
const invoke = (command, args) => window.__TAURI__.core.invoke(command, args)
document.querySelectorAll('[data-i]').forEach((i) => (i.innerHTML = icon(i.dataset.i)))
const channels = {
  diffuse: '底色 A',
  diffuse2: '底色 B',
  normal: '法线',
  environment: '环境',
  specular: '高光',
}
let view, result, stage, pageShown
const browser = createBrowser(choose, icon)
const library = createLibrary(invoke, browser.go, channels)
$('diagnose').onclick = () => openChecks(result, invoke, browser.go, dialog)
const inspector = createMeshInspector(invoke, browser, channels, dialog, refreshEdited)
const agent = createAgentPanel(invoke, dialog, () => ({
  data: result,
  ...browser.location,
  actor: stage?.snapshot,
  texture: library.selected?.texture,
  layer: library.layer,
  material: inspector.material,
}))
installTransfer({
  invoke,
  browser,
  dialog,
  info,
  library: () => result,
  reload: () => openProject('reload'),
  actor: () => stage?.snapshot,
})
async function refreshEdited(plan) {
  await openProject('reload')
  if (!$('modal').open)
    info(
      '已保存 ' +
        plan.archive +
        '　·　' +
        plan.difference.target +
        '　·　原件备份位于 Resource/.openbrf-studio/',
    )
}
function choose(page, id, selection, keep) {
  const mesh = page === 'mesh',
    flat = page === 'material' || page === 'texture',
    before = pageShown
  pageShown = page
  $('threeView').hidden = flat
  $('imageView').hidden = $('assetProps').hidden = !flat
  library.clear()
  if (!mesh) inspector.clear()
  if (flat) {
    stage.clear()
    $('props').hidden = $('loadout').hidden = $('transport').hidden = true
    return library.show(page, id, result)
  }
  for (const k of ['props', 'orientation', 'axes']) $(k).hidden = !mesh
  for (const k of ['loadout', 'direction', 'transport', 'pin']) $(k).hidden = mesh
  if (mesh) {
    if (before !== 'mesh') stage.clear()
    return inspector.select(selection, keep)
  }
  $('inspector').replaceChildren()
  $('recordNum').textContent = $('name').textContent = $('file').textContent = ''
  if (id >= 0) return stage.select(page, id)
  stage.clear()
  $('transport').hidden = $('pin').hidden = true
  $('notice').textContent = '没有匹配结果'
}

function info(message) {
  $('status').textContent = $('status').title = message
}
function dialog(title, content) {
  $('title').textContent = title
  $('detail').replaceChildren(content)
  $('modal').showModal()
}
$('saveImage').onclick = async () => {
  const flat = !$('imageView').hidden
  const params = flat ? library.selected : { name: $('name').textContent, image: view?.capture() }
  if (!params || (!flat && (!params.image || !params.name)))
    return dialog('无法导出', '请先选中可预览的资源。')
  $('saveImage').disabled = true
  try {
    const file = await invoke('save_preview', params)
    if (file) info('已导出 ' + file)
  } catch (e) {
    dialog('导出失败', String(e))
  } finally {
    $('saveImage').disabled = false
  }
}
$('close').onclick = () => $('modal').close()
$('missing').onclick = () =>
  dialog('资源加载提示', [...result.summary.warnings, ...result.summary.missing].join('\n'))

async function openProject(mode) {
  agent.suspend()
  const actions = document.querySelectorAll('[data-open]')
  actions.forEach((b) => (b.disabled = true))
  const previous = $('status').textContent
  info('正在读取资源…')
  try {
    const data = await invoke('load_project', { mode })
    if (!data) return info(previous)
    Object.assign(data, await invoke('asset_index'))
    const restored = mode === 'reload' ? restoreSelection(result, data, browser.location) : null
    result = data
    const s = data.summary
    for (const id of ['workspace', 'reload', 'game', 'pages', 'diagnose', 'saveImage'])
      $(id).hidden = false
    $('welcome').hidden = true
    $('module').textContent = s.module
    $('missing').hidden = !s.missing.length && !s.warnings.length
    $('missing').textContent = s.missing.length + s.warnings.length + ' 项提示'
    info(
      [
        s.archives.length + ' BRF',
        s.mesh_count.toLocaleString() + ' 网格',
        s.item_count.toLocaleString() + ' 物品',
        s.troop_count.toLocaleString() + ' 兵种',
        s.game_found ? '已关联本体' : '未关联本体，请选本体目录',
      ].join('　·　'),
    )
    try {
      view ??= createViewport($('viewport'))
    } catch {
      $('notice').textContent = 'WebGL 2 不可用，只显示资源属性'
    }
    stage?.dispose()
    pageShown = null
    inspector.load(data, view)
    stage = createStage(data, view, invoke, browser.go, dialog)
    browser.load(data, restored)
  } catch (e) {
    info(previous)
    dialog('读取失败', String(e))
  } finally {
    actions.forEach((b) => (b.disabled = false))
    agent.refresh()
  }
}
for (const b of document.querySelectorAll('[data-open]'))
  b.onclick = () => openProject(b.dataset.open)

for (const b of $('modes').children)
  b.onclick = () => {
    for (const n of $('modes').children) n.classList.toggle('active', n === b)
    view?.material(b.dataset.view)
  }
$('grid').onclick = () => {
  $('grid').classList.toggle('active')
  view?.toggleGrid()
}
$('orientation').onchange = (e) => view?.orientation(e.target.value)
$('axes').onclick = () => {
  $('axes').classList.toggle('active')
  view?.toggleOrigin()
}
const reframe = () => view?.reset((Number($('direction').value) * Math.PI) / 180)
$('reset').onclick = reframe
window.onkeydown = (e) => {
  if (
    ['INPUT', 'SELECT', 'TEXTAREA'].includes(e.target.tagName) ||
    $('modal').open ||
    !$('imageView').hidden
  )
    return
  if (e.key === 'f' && !e.metaKey && !e.ctrlKey) reframe()
  if (e.code === 'Space' && !$('transport').hidden && e.target.tagName !== 'BUTTON') {
    e.preventDefault()
    stage?.toggle()
  }
}

async function start() {
  const job = await invoke('export_job')
  if (!job) return openProject('startup')
  await exportScene(job, invoke, $('viewport'))
}
start().catch((e) => dialog('启动失败', String(e)))
