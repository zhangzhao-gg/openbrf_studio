/*
 * [INPUT]: 资源定义、使用位置、DDS 解码器与页面跳转
 * [OUTPUT]: 材质、当前通道、静态贴图与序列贴图检查器
 * [POS]: 资源详情和模型、装备、兵种之间的导航
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import { createPixels } from './pixels.js'
const $ = (id) => document.getElementById(id)
function node(tag, text, cls) {
  const el = document.createElement(tag)
  el.textContent = text
  if (cls) el.className = cls
  return el
}
function link(name, fn) {
  const b = node('button', name, 'assetLink')
  b.title = name
  b.onclick = fn
  return b
}
const labels = { material: '材质', mesh: '网格', item: '装备', troop: '兵种' }
function section(title, rows, target, go) {
  const group = document.createElement('details')
  group.className = 'referenceList'
  group.append(node('summary', title + '  ·  ' + rows.length))
  let from = 0
  const more = link('显示更多', append)
  function append() {
    more.remove()
    for (const row of rows.slice(from, from + 40)) {
      const b = link(row.name + '  #' + row.index + ' ↗', () => go(target, row.index))
      if (row.source) b.title = row.source
      group.append(b)
    }
    from += 40
    if (rows.length > from) group.append(more)
  }
  group.ontoggle = () => {
    if (group.open && !from) append()
  }
  return group
}
function references(host, users, page, go) {
  host.append(node('h3', '使用位置'))
  let total = 0
  for (const [target, label] of Object.entries(labels)) {
    const rows = users[target === 'mesh' ? 'meshes' : target + 's']
    if (target === page || !rows.length) continue
    total += rows.length
    const group = section(label, rows, target, go)
    host.append(group)
    if (total === rows.length && total <= 12) group.open = true
  }
  if (!total) host.append(node('p', '未找到静态引用', 'subtle'))
  else host.append(node('p', '按名称反查，包含同名候选。', 'subtle'))
}

export function createLibrary(invoke, go, channels) {
  const pixels = createPixels(invoke)
  const host = $('assetDetails')
  let serial = 0,
    layer
  function clear() {
    serial++
    layer = undefined
    pixels.clear()
    host.replaceChildren()
    $('assetNum').textContent = ''
  }
  function renderMaterial(asset, data) {
    host.append(node('label', '着色器'), node('div', asset.shader, 'field'))
    host.append(
      node('label', '高光指数与颜色'),
      node('div', asset.specular.map((v) => v.toFixed(2)).join('  '), 'field'),
    )
    host.append(node('h3', '贴图通道'))
    const slots = Object.keys(channels)
    let first
    asset.maps.forEach((name, i) => {
      if (!name || name.toLowerCase() === 'none') return
      const id = asset.images[i]
      const row = node('div', '', 'layer')
      const preview = link(channels[slots[i]] + ' · ' + name, () => {
        for (const b of host.querySelectorAll('.layer .active')) b.classList.remove('active')
        preview.classList.add('active')
        layer = slots[i]
        pixels.show(id, data.textures)
      })
      row.append(preview)
      if (id == null) preview.classList.add('unresolved')
      else {
        const jump = link('↗', () => go('texture', id))
        jump.title = '打开贴图与引用'
        row.append(jump)
        first ??= preview
      }
      host.append(row)
    })
    if (first) first.click()
    else $('imageError').textContent = '此材质没有可显示的贴图'
  }
  async function show(page, id, data) {
    const run = ++serial
    const type = page === 'texture'
    $('assetTitle').textContent = type ? '贴图属性' : '材质属性'
    if (id < 0) {
      $('imageError').textContent = '没有匹配结果'
      return
    }
    const asset = (type ? data.textures : data.materials)[id]
    const bank = data.summary.archives[asset.source]
    $('assetNum').textContent = '#' + id
    host.append(node('strong', asset.name), node('div', bank?.file ?? '独立 DDS 文件', 'field'))
    if (bank)
      host.append(
        node(
          'p',
          (bank.origin === 'mod' ? '模组' : '本体') +
            ' · ' +
            (bank.line ? 'module.ini L' + bank.line : '核心包'),
          'subtle',
        ),
      )
    if (asset.flags != null)
      host.append(
        node('label', '标志位'),
        node('div', '0x' + asset.flags.toString(16).toUpperCase().padStart(8, '0'), 'field'),
      )
    if (type) {
      const path =
        (asset.provider === 'mod' ? '模组' : '本体') + ' / ' + asset.folder + ' / ' + asset.file
      if (asset.frames?.length) {
        const missing = asset.frames.flatMap((f, i) => (f == null ? [i] : []))
        host.append(
          node('label', '贴图序列'),
          node('div', asset.frames.length + ' 帧 · 编号从 0 开始', 'field'),
        )
        if (missing.length) host.append(node('p', '缺少帧 ' + missing.join('、'), 'warning'))
      } else {
        host.append(node('label', '实际文件'), node('div', asset.file ? path : '未匹配', 'field'))
      }
      pixels.show(id, data.textures)
    } else renderMaterial(asset, data)
    try {
      const users = await invoke('resource_users', { kind: page, name: asset.name })
      if (run === serial) references(host, users, page, go)
    } catch (e) {
      if (run === serial) host.append(node('p', String(e), 'warning'))
    }
  }
  return {
    show,
    clear,
    get layer() {
      return layer
    },
    get selected() {
      return pixels.selected
    },
  }
}
