/*
 * [INPUT]: 当前 MOD 索引、资源操作及 Tauri 调用
 * [OUTPUT]: 操作表单、文件与映射预览和确认写入
 * [POS]: 桌面编辑和跨包粘贴共用的确认界面
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

export function el(tag, text, cls) {
  const node = document.createElement(tag)
  if (text != null) node.textContent = text
  if (cls) node.className = cls
  return node
}
export function btn(text, fn, cls) {
  const b = el('button', text, cls)
  b.type = 'button'
  b.onclick = fn
  return b
}
const label = { mesh: '模型', material: '材质', texture: '贴图', shader: '着色器' }
const verb = {
  reuse: '复用',
  insert: '新增',
  cut: '移出',
  delete: '删除',
  reference: '引用',
  update: '修改',
  rename: '改名',
}
const $ = (id) => document.getElementById(id)
function row(box, name, field) {
  const line = el('label', null, 'xField')
  line.append(el('span', name), field)
  box.append(line)
  return field
}
function text(box, title, value = '') {
  const input = el('input')
  input.value = value
  input.spellcheck = false
  return row(box, title, input)
}
function select(box, title, values, current) {
  const input = el('select')
  for (const [key, value] of values) input.add(new Option(value, key))
  if (values.some(([k]) => k === current)) input.value = current
  return row(box, title, input)
}
function suggest(box, field, id, values) {
  if (!$(id)) {
    const list = el('datalist')
    list.id = id
    for (const v of new Set(values)) list.append(new Option(v, v))
    box.append(list)
  }
  field.setAttribute('list', id)
}
function material(box, data, old) {
  const shader = text(box, '着色器', old?.shader ?? 'simple_shader')
  suggest(
    box,
    shader,
    'xShaders',
    data.materials.map((m) => m.shader),
  )
  const flags = text(box, '标志位', '0x' + (old?.flags ?? 0).toString(16))
  const labels = ['底色 A', '底色 B', '法线', '环境', '高光']
  const maps = labels.map((l, i) => {
    const f = text(box, l, old?.maps[i] ?? 'none')
    suggest(box, f, 'xTextures', [
      'none',
      ...data.textures.map((t) => t.name.replace(/\.dds$/i, '')),
    ])
    return f
  })
  const spec = text(box, '光泽度 / RGB', (old?.specular ?? [0, 0, 0, 0]).join('  '))
  return () => {
    const specular = spec.value
      .trim()
      .split(/[\s,]+/)
      .map(Number)
    if (
      !Number.isInteger(Number(flags.value)) ||
      specular.length !== 4 ||
      !specular.every(Number.isFinite)
    )
      throw Error('请检查标志位和四个高光参数')
    return {
      shader: shader.value.trim(),
      flags: Number(flags.value),
      maps: maps.map((f) => f.value.trim() || 'none'),
      specular,
    }
  }
}
function output(form, data, req, preferred) {
  const list = data.summary.archives.filter((a) => a.editable).map((a) => [a.file, a.file])
  const mustCreate = ['new', 'save_as'].includes(req.op)
  const choice = mustCreate
    ? null
    : select(form, '目标资源包', [['', '＋ 新建 BRF'], ...list], preferred)
  const name = text(form, '新包名', 'studio_import.brf')
  const note = el(
    'small',
    req.op === 'save_as'
      ? '另存到 Resource 目录，保留现有加载顺序。'
      : '新包保存到 Resource 并注册到 module.ini。',
  )
  form.append(note)
  const update = () => {
    note.hidden = name.parentElement.hidden = !!choice?.value
  }
  if (choice) choice.onchange = update
  update()
  const original = req.op === 'save_as' ? select(form, '另存来源', list, preferred) : null
  return () => ({
    create: !choice?.value,
    archive: choice?.value || name.value.trim(),
    ...(original ? { name: original.value } : {}),
  })
}
function summary(plan) {
  const box = el('section', null, 'xReview')
  box.append(
    el(
      'b',
      plan.files.length
        ? '将变更 ' + plan.files.length + ' 个文件'
        : '无需写入，目标已具备这些资源',
    ),
  )
  if (plan.source !== plan.target) box.append(el('small', '来源　' + plan.source))
  box.append(el('small', '目标　' + plan.target))
  if (plan.items.length) box.append(el('p', plan.items.length + ' 项装备资源 · 保留物品和兵种定义'))
  const rows = el('div', null, 'xFiles')
  for (const f of plan.files)
    rows.append(
      el(
        'code',
        (f.source ? '来源　' : '') +
          (f.before == null ? '＋ ' : f.after == null ? '− ' : '↻ ') +
          f.path,
      ),
    )
  box.append(rows)
  for (const w of plan.warnings) box.append(el('p', w, 'xWarn'))
  if (plan.mapping.length) {
    const detail = el('details')
    detail.append(el('summary', '资源映射 · ' + plan.mapping.length))
    for (const m of plan.mapping) {
      const line = el('div', null, 'xLine')
      line.append(
        el('small', label[m.kind] + ' · ' + verb[m.action]),
        el('code', m.from && m.to && m.from !== m.to ? m.from + ' → ' + m.to : m.to || m.from),
      )
      detail.append(line)
    }
    box.append(detail)
  }
  return box
}

function reveal(ctx, request, plan) {
  const data = ctx.library()
  for (const [kind, list] of [
    ['mesh', data.meshes],
    ['material', data.materials],
    ['texture', data.textures],
  ]) {
    const line = plan.mapping.find(
      (m) => m.kind === kind && ['insert', 'rename'].includes(m.action),
    )
    if (!line) continue
    const id = list.findIndex(
      (r) =>
        r.name === line.to &&
        (line.action === 'rename' || data.summary.archives[r.source]?.file === request.archive),
    )
    if (id < 0) continue
    ctx.browser.go(kind, id)
    if (kind === 'mesh' && request.op === 'full') ctx.browser.group()
    return
  }
}
export function form(ctx, req, title, preferred, selected) {
  const { invoke, dialog, info, reload, library } = ctx,
    data = library()
  const modal = $('modal'),
    box = el('section', null, 'xForm')
  const fields = el('div', null, 'xFields')
  const note = el('small', null, 'xWarn')
  const actions = el('div', null, 'xActions')
  box.append(fields, note, actions)
  const op = req.op
  if (req.source) fields.append(el('small', '来自 ' + req.source))
  if (req.file) fields.append(el('small', req.file))
  if (['delete', 'cut', 'rename'].includes(op))
    fields.append(
      el(
        'p',
        op === 'cut'
          ? '确认后移除源包内的选中记录。共享依赖与磁盘 DDS 保留。'
          : (selected?.name ?? '') + '　仅修改资源，物品和兵种定义保持原样。',
        'xWarn',
      ),
    )
  const getTarget = ['delete', 'rename', 'update', 'undo', 'redo'].includes(op)
    ? () => ({})
    : output(fields, data, req, preferred)
  let name, mat, version
  if (['rename', 'material', 'dds', 'obj'].includes(op))
    name = text(
      fields,
      '名称',
      op === 'rename'
        ? selected.name
        : (req.file
            ?.split(/[\\/]/)
            .at(-1)
            .replace(/\.[^.]+$/, '') ?? ''),
    )
  if (op === 'new')
    version = select(
      fields,
      '格式',
      [
        ['1', 'Warband v1'],
        ['0', 'Mount & Blade'],
      ],
      '1',
    )
  if (op === 'obj') {
    mat = text(fields, '使用材质', selected?.material ?? data.materials[0]?.name)
    suggest(
      fields,
      mat,
      'xMaterials',
      data.materials.map((m) => m.name),
    )
    fields.append(el('small', '单材质静态 OBJ，使用三角面或四边面。'))
  }
  const params = ['material', 'update'].includes(op)
    ? material(fields, data, op === 'update' ? selected : null)
    : () => ({})
  if (op === 'update') fields.prepend(el('b', selected.name))
  const preview = btn('预览变更', () => run(), 'primary')
  const back = btn('返回修改', () => {
    review?.remove()
    fields.hidden = preview.hidden = false
    back.hidden = apply.hidden = true
    note.textContent = ''
  })
  const apply = btn('确认并保存', () => run(true), 'primary')
  back.hidden = apply.hidden = true
  actions.append(back, preview, apply)
  let review, plan, request
  async function run(save = false) {
    const controls = [preview, back, apply, $('close')]
    controls.forEach((b) => (b.disabled = true))
    note.textContent = save ? '正在写入并校验…' : '正在检查资源与文件…'
    const block = (e) => e.preventDefault()
    modal.addEventListener('cancel', block)
    try {
      if (!save) {
        request = { ...req, ...getTarget(), ...params() }
        if (name) request.name = name.value.trim()
        if (version) request.warband = version.value === '1'
        if (mat) request.material = mat.value.trim()
      }
      const next = await invoke('resource_plan', { request, token: save ? plan.token : null })
      if (!save) {
        plan = next
        fields.hidden = preview.hidden = true
        back.hidden = false
        apply.hidden = !plan.files.length
        note.textContent = ''
        review = summary(plan)
        box.prepend(review)
        $('detail').scrollTop = 0
        return
      }
      modal.close()
      await reload()
      if (!modal.open) reveal(ctx, request, next)
      info('已保存 · ' + next.files.length + ' 个文件　可在编辑菜单撤销')
    } catch (e) {
      note.textContent = String(e)
      if (!req.source && String(e).includes('原来源目录')) {
        const choose = btn('选择剪切的来源 MOD', async () => {
          const source = await invoke('resource_input', { kind: 'history' })
          if (source) {
            req.source = source
            choose.remove()
            await run()
          }
        })
        actions.prepend(choose)
      }
    } finally {
      controls.forEach((b) => (b.disabled = false))
      modal.removeEventListener('cancel', block)
    }
  }
  dialog(title, box)
  if (['undo', 'redo', 'delete'].includes(op)) run()
}
