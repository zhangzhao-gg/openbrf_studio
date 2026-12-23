/*
 * [INPUT]: 网格选集、材质候选、Three.js 视口和已加载资源索引
 * [OUTPUT]: 组合统计、精度选择、当前材质来源与单件修改预览
 * [POS]: 静态网格视图与右侧属性面板之间的协调层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import { assemble } from './assembly.js'
import { createAssets } from '../scene/assets.js'
import { createEditor } from '../workbench/editor.js'

const $ = (id) => document.getElementById(id)
const precision = (level) => (level.lod == null ? '原模' : 'LOD ' + level.lod)
const fullName = (source) => source.file + (source.line ? ' · module.ini L' + source.line : ' · 核心')

function showBounds(box, multiple) {
  $('bounds').hidden = !box
  if (!box) return
  $('bounds').querySelector('summary').textContent = (multiple ? '整体范围' : '空间范围') + ' · XYZ'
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

function totals(bundle) {
  const multiple = bundle.parts.size > 1
  const rows = [...bundle.parts.values()].map((p) => p.trace?.mesh).filter(Boolean)
  const sum = (field) => rows.reduce((n, m) => n + m[field], 0)
  const stats = [
    ['顶点', sum('vertices')],
    ['三角面', sum('triangles')],
  ]
  if (multiple)
    stats.push(
      ['已绘制网格', bundle.group.children.length],
      ['材质名', new Set(rows.map((m) => m.material)).size],
    )
  else stats.push(['骨骼组', sum('bones')], ['形变帧', sum('morphs')])
  $('stats').replaceChildren(
    ...stats.map(([label, value]) => {
      const div = document.createElement('div'),
        b = document.createElement('b')
      b.textContent = value.toLocaleString()
      div.append(label, b)
      return div
    }),
  )
  showBounds(bundle.bounds ?? rows[0]?.bounds, multiple)
}

function levels(selection) {
  const { family, level, sameLevel } = selection.describe()
  $('levelControl').hidden = !sameLevel || family.levels.length < 2
  if ($('levelControl').hidden) return
  $('meshLevel').replaceChildren(
    ...family.levels.map((target, i) => {
      const match = selection.atLevel(target)
      const text = match
        ? precision(target) + ' · ' + match.ids.size + ' 件'
        : precision(target) + ' · 缺少对应分件'
      const option = new Option(text, i, false, target === level)
      option.disabled = !match
      return option
    }),
  )
}

function thumbnailRow(map, channels) {
  const row = document.createElement('button')
  row.className = 'map'
  row.innerHTML = '<canvas class="thumb"></canvas><div><span></span><div></div><span></span></div>'
  const label = row.lastChild
  label.firstChild.textContent = channels[map.slot]
  label.children[1].textContent = map.file || map.name
  $('maps').append(row)
  return row
}

function thumbnail(canvas, source) {
  canvas.width = canvas.height = 100
  const scale = 100 / Math.max(source.width, source.height)
  const w = source.width * scale,
    h = source.height * scale
  canvas.getContext('2d').drawImage(source, (100 - w) / 2, (100 - h) / 2, w, h)
}

export function createMeshInspector(invoke, browser, channels, dialog, reload) {
  const assets = createAssets(invoke)
  const editor = createEditor(invoke, channels, stageDraft, reload)
  let view,
    library,
    bundle,
    selection,
    current,
    serial = 0
  const multiple = () => selection.ids.size > 1
  const active = () => bundle?.parts.get(current)

  function clear() {
    if (!bundle) return
    serial++
    editor.reset()
    bundle.dispose()
    view?.clear()
    bundle = selection = current = null
    $('maps').replaceChildren()
    $('viewport').classList.remove('busy')
    $('meshWarnings').hidden = true
    $('notice').textContent = ''
  }
  function load(data, viewport) {
    clear()
    assets.clear()
    library = data
    view = viewport
  }
  async function select(next, keep) {
    const preserve = keep && !!bundle?.group.children.length
    const ids = [...next.ids]
    const previous = $('editor').hidden ? bundle : null
    const run = ids.length ? assemble(ids, invoke, assets, view?.draw ?? (() => {}), previous) : null
    clear()
    bundle = run
    selection = next
    current = selection.current
    $('meshBody').hidden = true
    $('meshTitle').textContent = multiple() ? '组合属性' : '模型属性'
    $('origin').textContent = $('name').textContent = $('file').textContent = ''
    if (!run) {
      $('notice').textContent = $('count').textContent === '0' ? '没有匹配的网格' : '请选择网格'
      return
    }
    $('viewport').classList.add('busy')
    $('notice').textContent = ''
    try {
      await run.ready
      if (bundle !== run) return
      if (view && bundle.group.children.length) view.show(bundle, preserve)
      showSummary(ids)
      showPart()
      $('meshBody').hidden = false
      $('meshBody').scrollTop = 0
      if (!view) $('notice').textContent = 'WebGL 2 不可用，只显示资源属性'
      else if (!bundle.group.children.length) $('notice').textContent = '没有可绘制的三角面'
    } catch (e) {
      if (bundle === run) $('notice').textContent = String(e)
    } finally {
      if (bundle === run) $('viewport').classList.remove('busy')
    }
  }

  function showSummary(ids) {
    const { family, level, sameLevel } = selection.describe()
    const source = library.summary.archives[library.meshes[current].source]
    const files = new Set(ids.map((id) => library.meshes[id].source))
    const title = sameLevel ? family.name : '组合预览'
    $('name').textContent = multiple()
      ? title + ' · ' + ids.length + ' 件'
      : library.meshes[current].name
    $('origin').textContent = multiple()
      ? ids.length + ' 个网格'
      : source.origin === 'base'
        ? '本体'
        : '模组'
    $('file').textContent =
      files.size > 1
        ? files.size + ' 个 BRF'
        : fullName(source) + (sameLevel ? ' · ' + precision(level) : '')
    $('partControl').hidden = !multiple()
    $('meshPart').replaceChildren(
      ...ids.map((id) => new Option(library.meshes[id].name + '  #' + id, id)),
    )
    totals(bundle)
    levels(selection)
    const uses = library.roster.items.filter((it) =>
      it.models.some((m) => m.parts.some((id) => selection.ids.has(id))),
    )
    $('uses').replaceChildren(
      ...uses.map((it) => {
        const b = document.createElement('button')
        b.className = 'meshLink'
        b.textContent = '装备 · ' + it.name + '  #' + it.index + '  ↗'
        b.onclick = () => browser.go('item', it.index)
        return b
      }),
    )
    showWarnings()
  }

  function showWarnings() {
    const warnings = bundle.errors
    if (bundle.small) warnings.unshift('超过 32 件，使用小尺寸贴图预览。')
    const b = $('meshWarnings')
    b.hidden = !warnings.length
    b.textContent = warnings.length + ' 项预览提示 ↗'
    b.onclick = () => dialog('预览提示', warnings.join('\n'))
  }

  function focus(id) {
    if (!bundle?.parts.has(id) || id === current) return
    browser.focus(id)
    current = id
    showPart()
  }
  function showPart() {
    const part = active(),
      trace = part.trace
    const materials = trace?.materials ?? []
    $('meshPart').value = current
    $('partNumber').textContent = $('meshPart').selectedIndex + 1 + ' / ' + bundle.parts.size
    $('partSource').textContent = trace
      ? trace.source.file + ' · ' + trace.mesh.triangles.toLocaleString() + ' 面'
      : '无法读取此分件'
    $('material').textContent = trace?.mesh.material ?? '—'
    $('candidate').replaceChildren(
      ...materials.map((m, i) => new Option(i + 1 + ' · ' + m.source.file, i)),
    )
    $('candidate').selectedIndex = materials.indexOf(part.definition)
    $('candidate').disabled = materials.length < 2
    $('conflict').textContent =
      materials.length > 1 ? '有多份同名定义，可切换预览。' : materials.length ? '' : '未找到材质定义'
    showMaterial(part.definition)
  }

  function showMaterial(mat) {
    if (!multiple() && active().trace) editor.bind(current, active().trace, mat)
    paint(active(), mat)
  }
  function stageDraft(change, mat) {
    view?.applyDraft(change)
    if (!change && active())
      paint(active(), mat ?? active().trace.materials[$('candidate').selectedIndex])
  }
  function paint(part, mat) {
    const gen = ++serial
    $('maps').replaceChildren()
    $('shader').textContent = mat?.shader || '—'
    $('mapCount').textContent = mat?.maps.length || '0'
    if (mat !== part.definition)
      part.apply(mat).then(() => {
        if (bundle?.parts.get(part.id) === part) showWarnings()
      })
    for (const map of mat?.maps ?? []) showMap(part, map, gen)
  }

  async function showMap(part, map, gen) {
    const row = thumbnailRow(map, channels)
    const meta = row.lastChild.lastChild
    try {
      const tex = await part.texture(map)
      if (serial !== gen) return
      const { data, width, height } = tex.image
      const canvas = document.createElement('canvas')
      canvas.width = width
      canvas.height = height
      const bytes = new Uint8ClampedArray(data.buffer, data.byteOffset, data.byteLength)
      canvas.getContext('2d').putImageData(new ImageData(bytes, width, height), 0, 0)
      thumbnail(row.firstChild, canvas)
      meta.textContent = width + ' × ' + height + ' · ' + (map.origin === 'mod' ? '模组' : '本体')
      row.onclick = () => dialog(map.file || map.name, canvas)
    } catch (e) {
      meta.textContent = String(e)
      row.disabled = true
    }
  }

  $('meshPart').onchange = () => focus(Number($('meshPart').value))
  $('viewport').addEventListener('studio-mesh', (e) => focus(e.detail?.mesh))
  $('candidate').onchange = () => showMaterial(active().trace.materials[$('candidate').selectedIndex])
  return {
    load,
    select,
    clear,
    get material() {
      const def = active()?.definition
      if (!def || !$('editor').hidden) return
      return { name: def.name, archive: def.source.file }
    },
  }
}
