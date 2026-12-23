/*
 * [INPUT]: Tauri 命令、页面控件与视口
 * [OUTPUT]: 列表、模型属性、贴图交互和编辑后重新定位
 * [POS]: 前端状态管理
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import { createViewport } from './viewport.js'

import { createLibrary } from './resources/library.js'
import { openChecks } from './resources/checks.js'
import { createEditor } from './workbench/editor.js'
import { createBrowser } from './workbench/browser.js'
import { createStage } from './workbench/stage.js'
import { decodePixels } from './scene/assets.js'

const icons = {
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
let view,
  result,
  selected = -1,
  active,
  revision = 0,
  stage
const browser = createBrowser(choose, icon)
const library = createLibrary(invoke, browser.go, channels)
$('diagnose').onclick = () => openChecks(result, invoke, browser.go, dialog)
const editor = createEditor(invoke, channels, stageDraft, refreshEdited)
function stageDraft(change, mat) {
  view?.applyDraft(change)
  if (!change && active) paintMaterial(mat ?? active.materials[$('candidate').selectedIndex])
}
async function refreshEdited(plan) {
  const focus = { mesh: active.mesh.name, file: active.source.file }
  await openProject('reload', focus)
  if (!$('modal').open)
    info(
      '已保存 ' +
        plan.archive +
        '　·　' +
        plan.difference.target +
        '　·　原件备份位于 Resource/.openbrf-studio/',
    )
}
function choose(page, id) {
  editor.reset()
  revision++
  const mesh = page === 'mesh',
    flat = page === 'material' || page === 'texture'
  $('threeView').hidden = flat
  $('imageView').hidden = $('assetProps').hidden = !flat
  library.clear()
  if (flat) {
    stage.clear()
    view?.clear()
    $('props').hidden = $('loadout').hidden = true
    $('transport').hidden = true
    selected = -1
    return library.show(page, id, result)
  }
  for (const k of ['props', 'orientation', 'axes']) $(k).hidden = !mesh
  for (const k of ['loadout', 'direction', 'transport', 'pin']) $(k).hidden = mesh
  if (mesh || id < 0) stage.clear()
  if (mesh) return select(id)
  $('inspector').replaceChildren()
  $('recordNum').textContent = ''
  $('name').textContent = $('file').textContent = ''
  if (id >= 0) {
    if (selected >= 0) view?.clear()
    selected = -1
    stage.select(page, id)
  } else {
    $('transport').hidden = $('pin').hidden = true
    $('notice').textContent = '没有匹配结果'
  }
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

async function openProject(mode, focus) {
  const actions = document.querySelectorAll('[data-open]')
  actions.forEach((b) => (b.disabled = true))
  const previous = $('status').textContent
  info('正在读取资源…')
  try {
    const data = await invoke('load_project', { mode })
    if (!data) return info(previous)
    Object.assign(data, await invoke('asset_index'))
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
    stage = createStage(data, view, invoke, browser.go, dialog)
    browser.load(data, focus)
  } catch (e) {
    info(previous)
    dialog('读取失败', String(e))
  } finally {
    actions.forEach((b) => (b.disabled = false))
  }
}
for (const b of document.querySelectorAll('[data-open]')) b.onclick = () => openProject(b.dataset.open)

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

function showBounds(box) {
  $('bounds').hidden = !box
  if (!box) return
  const table = $('sizes')
  table.replaceChildren()
  for (const [label, ...values] of [
    ['', 'X', 'Y', 'Z'],
    ['尺寸', ...box.size],
    ['中心', ...box.center],
    ['最小', ...box.min],
    ['最大', ...box.max],
  ]) {
    const row = table.insertRow()
    for (const v of [label, ...values]) {
      const cell = row.insertCell()
      cell.textContent = typeof v === 'number' ? v.toFixed(4) : v
      cell.title = String(v)
    }
  }
}
async function select(id) {
  selected = id
  const gen = ++revision
  view?.clear()
  $('props').lastElementChild.hidden = true
  $('origin').textContent = $('name').textContent = $('file').textContent = ''
  if (view) $('notice').textContent = id < 0 ? '没有匹配的网格' : ''
  if (id < 0) return
  try {
    const trace = await invoke('inspect_mesh', { id })
    if (gen !== revision) return
    active = trace
    const { mesh, source, materials } = trace
    $('name').textContent = mesh.name
    $('file').textContent = source.file + (source.line ? ' · module.ini L' + source.line : ' · 核心')
    $('origin').textContent = source.origin === 'base' ? '本体' : '模组'
    $('stats').replaceChildren(
      ...['顶点', '三角面', '骨骼组', '形变帧'].map((label, i) => {
        const d = document.createElement('div'),
          b = document.createElement('b')
        b.textContent = [mesh.vertices, mesh.triangles, mesh.bones, mesh.morphs][i].toLocaleString()
        d.append(label, b)
        return d
      }),
    )
    showBounds(mesh.bounds)
    const users = result.roster.items.filter((it) => it.models.some((m) => m.parts.includes(id)))
    $('uses').replaceChildren(
      ...users.map((it) => {
        const b = document.createElement('button')
        b.className = 'meshLink'
        b.textContent = '装备 · ' + it.name + '  #' + it.index + '  ↗'
        b.onclick = () => browser.go('item', it.index)
        return b
      }),
    )
    $('material').textContent = mesh.material
    $('candidate').replaceChildren(
      ...materials.map((m, i) => new Option(i + 1 + ' · ' + m.source.file, i)),
    )
    $('candidate').disabled = materials.length < 2
    $('conflict').textContent =
      materials.length > 1 ? '有多份同名定义，可切换预览。' : materials.length ? '' : '未找到材质定义'
    if (view) {
      try {
        const data = await invoke('geometry', { id })
        if (gen === revision) view.show(data, mesh.bounds)
      } catch (e) {
        if (gen === revision) $('notice').textContent = String(e)
      }
    }
    if (gen !== revision) return
    $('props').lastElementChild.hidden = false
    showMaterial()
  } catch (e) {
    if (gen === revision) $('notice').textContent = String(e)
  }
}
function showMaterial() {
  const mat = active.materials[$('candidate').selectedIndex]
  editor.bind(selected, active, mat)
  paintMaterial(mat)
}
function paintMaterial(mat) {
  const gen = ++revision
  view?.configure(mat)
  $('maps').replaceChildren()
  $('shader').textContent = mat?.shader || '—'
  $('mapCount').textContent = mat?.maps.length || '0'
  for (const tex of mat?.maps || []) thumbnail(tex, gen)
}
$('candidate').onchange = showMaterial
async function thumbnail(tex, gen) {
  const row = document.createElement('button')
  row.className = 'map'
  row.innerHTML = '<canvas class="thumb"></canvas><div><span></span><div></div><span></span></div>'
  const [c, d] = row.children
  d.firstChild.textContent = channels[tex.slot]
  d.children[1].textContent = tex.file || tex.name
  $('maps').append(row)
  try {
    const raw = await invoke('texture', { id: selected, name: tex.name })
    const { pixels, width: w, height: y } = decodePixels(raw)
    if (gen !== revision) return
    view?.paint(tex.slot, pixels, w, y)
    const canvas = document.createElement('canvas')
    canvas.width = w
    canvas.height = y
    canvas
      .getContext('2d')
      .putImageData(new ImageData(new Uint8ClampedArray(pixels.buffer, 8), w, y), 0, 0)
    c.width = 100
    c.height = 100
    const ratio = 100 / Math.max(w, y)
    c.getContext('2d').drawImage(
      canvas,
      (100 - w * ratio) / 2,
      (100 - y * ratio) / 2,
      w * ratio,
      y * ratio,
    )
    d.lastChild.textContent = w + ' × ' + y + ' · ' + (tex.origin === 'mod' ? '模组' : '本体')
    row.onclick = () => dialog(tex.file, canvas)
  } catch (e) {
    d.lastChild.textContent = String(e)
    row.disabled = true
  }
}
async function start() {
  const job = await invoke('export_job')
  if (!job) return openProject('startup')
  const { exportScene } = await import('./scene/export.js')
  await exportScene(job, invoke, $('viewport'))
}
start().catch((e) => dialog('启动失败', String(e)))
