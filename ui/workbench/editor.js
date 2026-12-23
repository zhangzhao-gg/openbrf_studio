/*
 * [INPUT]: 当前网格、材质候选、Rust 变更计划与三维显示回调
 * [OUTPUT]: 临时试用、可审阅的文件差异和显式确认操作
 * [POS]: 右侧属性栏的资源编辑器
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
const $ = (id) => document.getElementById(id)
const titles = {
  assign: '替换材质',
  retexture: '替换贴图',
  transform: '缩放与位置',
  revert: '回退上次修改',
}
const option = (name, key) => new Option(name, key)
function axes(id) {
  for (const axis of 'XYZ') {
    const input = document.createElement('input')
    Object.assign(input, {
      type: 'number',
      step: id === 'rotateBy' ? '1' : '0.01',
      value: '0',
      title: axis,
    })
    input.setAttribute('aria-label', axis + ' ' + (id === 'rotateBy' ? '角度' : '位移'))
    $(id).append(input)
  }
}
function vector(id) {
  return [...$(id).children].map((i) => i.valueAsNumber)
}
function message(text, warn = false) {
  $('editMessage').classList.toggle('warn', warn)
  $('editMessage').textContent = text
}
function report(plan, channels) {
  const { difference: d, impact: i } = plan
  const summary = document.createElement('b'),
    diff = document.createElement('code'),
    users = document.createElement('span')
  summary.textContent =
    d.target + ' · ' + ({ geometry: '空间范围', material: '材质', ...channels }[d.field] ?? d.field)
  function value(text) {
    if (d.field !== 'geometry') return text || '无'
    const box = JSON.parse(text)
    const values = (a) => a.map((v) => v.toFixed(4)).join('  ')
    return box ? '尺寸 ' + values(box.size) + '\n中心 ' + values(box.center) : '无'
  }
  diff.textContent = value(d.before) + '\n↓\n' + value(d.after)
  users.textContent =
    '可能影响 ' + i.meshes.length + ' 网格 · ' + i.items.length + ' 物品 · ' + i.troops.length + ' 兵种'
  $('editReport').replaceChildren(summary, diff, users)
  $('editReport').hidden = false
}

export function createEditor(invoke, channels, draw, reload) {
  let active,
    options,
    planned,
    serial = 0,
    previewing = false
  const mode = () => $('operation').value
  const hidden = (id, v) => ($(id).hidden = v)
  axes('rotateBy')
  axes('moveBy')
  for (const [k, name] of Object.entries(channels)) $('mapSelect').add(option(name, k))

  function reset() {
    serial++
    active = options = planned = null
    previewing = false
    $('previewEdit').disabled = false
    hidden('modify', true)
    hidden('editor', true)
    hidden('meshBody', false)
  }
  function invalidate() {
    serial++
    planned = null
    hidden('editReport', true)
    hidden('applyEdit', true)
    hidden('previewEdit', false)
    $('previewEdit').disabled = false
    if (previewing) draw()
    previewing = false
    message('预览不会写入文件。')
  }

  function bind(id, trace, mat) {
    reset()
    active = { id, trace, mat }
    const controls = $('operation')
    controls.replaceChildren()
    if (trace.source.editable) controls.add(option(titles.assign, 'assign'))
    if (mat?.source.editable) controls.add(option(titles.retexture, 'retexture'))
    if (trace.source.editable) controls.add(option(titles.transform, 'transform'))
    if (!controls.length) return
    controls.add(option(titles.revert, 'revert'))
    const files = [trace.source, mat?.source].filter((a) => a?.editable).map((a) => a.file)
    $('undoArchive').replaceChildren(...[...new Set(files)].map((f) => option(f, f)))
    hidden('modify', false)
    $('modify').textContent = '编辑资源'
  }

  function suggest() {
    const field = $('newName')
    const values = mode() === 'assign' ? options?.materials : options?.textures
    const query = field.value.trim().toLowerCase()
    const names = (values ?? []).filter((s) => s.toLowerCase().includes(query)).slice(0, 60)
    if (mode() === 'retexture' && !query) names.unshift('none')
    $('suggestions').replaceChildren(
      ...names.map((name) => {
        const b = document.createElement('button')
        b.textContent = name === 'none' ? 'none · 清空通道' : name
        b.title = name
        b.onclick = () => {
          field.value = name
          invalidate()
          suggest()
        }
        return b
      }),
    )
  }
  function setup() {
    invalidate()
    const op = mode(),
      { mat, trace } = active
    const src = op === 'retexture' ? mat : trace
    const filename = src.source.file
    $('editTarget').textContent =
      op === 'revert' ? '从以下资源包回退最近一次修改' : filename + '\n' + (src.name ?? trace.mesh.name)
    hidden('undoArchive', op !== 'revert')
    hidden('referenceEdit', !['assign', 'retexture'].includes(op))
    hidden('mapSelect', op !== 'retexture')
    hidden('transformEdit', op !== 'transform')
    $('newName').value = ''
    const slot = $('mapSelect').value
    const current = op === 'assign' ? trace.mesh.material : mat?.maps.find((m) => m.slot === slot)?.name
    $('newName').placeholder = '当前 · ' + (current || '无')
    if (op === 'transform') {
      $('scaleBy').value = 1
      for (const i of document.querySelectorAll('#transformEdit span input')) i.value = 0
    }
    suggest()
  }

  function request() {
    const { trace, mat } = active,
      op = mode()
    const archive = trace.source.file,
      mesh = trace.mesh.name,
      to = $('newName').value.trim()
    if (op === 'revert') return { op, archive: $('undoArchive').value }
    if (op === 'transform') {
      const scale = $('scaleBy').valueAsNumber,
        offset = vector('moveBy'),
        rotate = vector('rotateBy')
      if (![...offset, ...rotate, scale].every(Number.isFinite) || scale <= 0)
        throw new Error('请填写有效数值，缩放需大于零')
      return { op, archive, mesh, scale, offset, rotate }
    }
    if (!to) throw new Error('请先选择目标名称')
    if (op === 'assign') return { op, archive, mesh, to }
    return { op, archive: mat.source.file, material: mat.name, slot: $('mapSelect').value, to }
  }

  async function preview() {
    const gen = ++serial
    $('previewEdit').disabled = true
    message('正在比较原文件与修改结果…')
    try {
      const change = request(),
        { op, to, slot } = change,
        { id, mat } = active
      const plan = await invoke('edit_plan', { request: change })
      if (gen !== serial) return
      if (op === 'assign') {
        const materials = await invoke('material_preview', { id, name: to })
        if (gen !== serial) return
        if (!materials.length) throw new Error('未找到材质')
        draw(null, materials[0])
      }
      if (op === 'retexture') {
        const maps = mat.maps.filter((m) => m.slot !== slot)
        if (plan.difference.after !== 'none') maps.push({ slot, name: plan.difference.after })
        draw(null, { ...mat, maps })
      }
      if (op === 'transform') draw(change)
      previewing = op !== 'revert'
      planned = { request: change, token: plan.token }
      report(plan, channels)
      $('applyEdit').textContent = op === 'revert' ? '确认回退' : '写入并备份'
      message(
        op === 'revert'
          ? '仅恢复下方差异，确认前仍显示当前模型。'
          : '尚未保存。确认后将原件保留在 Resource/.openbrf-studio/。',
      )
      hidden('previewEdit', true)
      hidden('applyEdit', false)
      $('applyEdit').scrollIntoView({ block: 'nearest' })
    } catch (e) {
      if (gen === serial) message(String(e), true)
    } finally {
      if (gen === serial) $('previewEdit').disabled = false
    }
  }

  async function apply() {
    if (!planned) return
    const locked = [document.querySelector('header'), $('workspace')]
    locked.forEach((node) => (node.inert = true))
    message('正在核对文件并写入…')
    try {
      const result = await invoke('edit_plan', planned)
      if (!result.applied) throw new Error('修改未保存')
      await reload(result)
    } catch (e) {
      invalidate()
      message(String(e), true)
    } finally {
      locked.forEach((node) => (node.inert = false))
    }
  }
  $('modify').onclick = async () => {
    if (!$('editor').hidden) return $('cancelEdit').click()
    const source = active
    hidden('editor', false)
    hidden('meshBody', true)
    $('modify').textContent = '属性'
    setup()
    try {
      const choices = await invoke('edit_options', { id: source.id })
      if (active === source) {
        options = choices
        suggest()
      }
    } catch (e) {
      if (active === source) message(String(e), true)
    }
  }
  $('cancelEdit').onclick = () => {
    invalidate()
    hidden('editor', true)
    hidden('meshBody', false)
    $('modify').textContent = '编辑资源'
  }
  $('operation').onchange = setup
  $('mapSelect').onchange = setup
  $('undoArchive').onchange = invalidate
  $('newName').oninput = () => {
    invalidate()
    suggest()
  }
  $('transformEdit').oninput = invalidate
  $('previewEdit').onclick = preview
  $('applyEdit').onclick = apply
  return { bind, reset }
}
