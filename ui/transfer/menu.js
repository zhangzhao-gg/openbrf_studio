/*
 * [INPUT]: 列表选集、装备预览与桌面资源剪贴板
 * [OUTPUT]: 资源编辑菜单、快捷键与装备清单
 * [POS]: 工作区选择与写入表单间的协调层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

import { form, btn, el } from './form.js'
import { slots } from '../workbench/browser.js'
const $ = (id) => document.getElementById(id)
const titles = {
  new: '新建 BRF',
  save_as: '另存 BRF',
  copy: '复制',
  full: '完整复制',
  cut: '剪切',
  paste: '粘贴到资源包',
  duplicate: '创建副本',
  rename: '重命名',
  delete: '删除记录',
  material: '新建材质',
  update: '编辑材质参数',
  dds: '导入 DDS',
  obj: '导入静态 OBJ',
  undo: '撤销资源操作',
  redo: '重做资源操作',
  agent: '复制给 Agent',
  mod: '新窗口打开 MOD',
  kit: '选择要复制的装备',
}
const keys = { copy: 'C', full: '⇧C', cut: 'X', paste: 'V', duplicate: 'D', undo: 'Z', redo: '⇧Z' }
const shortcut = navigator.platform.startsWith('Mac') ? '⌘' : 'Ctrl+'
export function installTransfer(ctx) {
  const { browser, library, invoke, info, dialog } = ctx
  const trigger = $('resourceMenu'),
    menu = el('div', null, 'xMenu')
  menu.setAttribute('role', 'menu')
  menu.hidden = true
  document.body.append(menu)
  const hide = () => {
    menu.hidden = true
    trigger.setAttribute('aria-expanded', 'false')
  }
  const fail = (e) => dialog('操作未完成', String(e))
  function context() {
    const data = library(),
      { page, id, ids } = browser.location
    const key = {
      mesh: 'meshes',
      texture: 'textures',
      material: 'materials',
      item: 'items',
      troop: 'troop',
    }[page]
    const item = page === 'item' || page === 'troop'
    const selected = (item ? data.roster[page + 's'] : data[key])[id]
    const source = data.summary.archives[selected?.source]
    const preferred = source?.editable ? source.file : ''
    const pick = { [key]: page === 'mesh' ? ids : page === 'troop' ? id : [id] }
    return { page, id, selected, preferred, pick, item, one: page !== 'mesh' || ids.length === 1 }
  }
  async function copy(op, pick) {
    await invoke('resource_clip', { request: { op, pick: selected ? pick : {} } })
    const msg =
      (op === 'cut' ? '已标记剪切，确认粘贴前保留源记录' : '已' + titles[op]) +
      ' · 切到目标 Studio 窗口按 ' +
      shortcut +
      'V'
    info(msg)
    const notice = $('agentNotice')
    notice.textContent = msg
    notice.hidden = false
    setTimeout(() => {
      if (notice.textContent === msg) notice.hidden = true
    }, 3700)
  }
  function kit(plan) {
    const { troop, outfit } = plan,
      items = library().roster.items
    const worn = Object.values(outfit.worn),
      ids = [...new Set([...troop.inventory, ...worn])].filter((i) => items[i])
    const box = el('section', null, 'xForm')
    const list = el('div', null, 'xKit')
    let selected = new Set(troop.inventory.filter((i) => items[i]))
    const current = btn('当前穿戴 · ' + worn.length, () => {
      selected = new Set(worn)
      draw()
    })
    const all = btn('全部库存 · ' + troop.inventory.length, () => {
      selected = new Set(troop.inventory)
      draw()
    })
    const reset = btn('清空', () => {
      selected.clear()
      draw()
    })
    const actions = el('div', null, 'xActions')
    actions.append(current, all, reset)
    const submit = btn(
      '',
      async () => {
        const inventory = troop.inventory.filter((i) => selected.has(i))
        const extra = worn.filter((i) => selected.has(i) && !troop.inventory.includes(i))
        try {
          await copy('full', { troop: troop.index, items: [...inventory, ...extra] })
          $('modal').close()
        } catch (e) {
          fail(e)
        }
      },
      'primary',
    )
    function draw() {
      list.replaceChildren()
      const count = ids.filter((i) => selected.has(i)).length
      submit.textContent = '完整复制 ' + count + ' 件装备的资源'
      submit.disabled = !count
      for (const id of ids) {
        const it = items[id],
          b = btn(
            '',
            () => {
              selected.has(id) ? selected.delete(id) : selected.add(id)
              draw()
            },
            'xPiece',
          )
        b.setAttribute('aria-pressed', selected.has(id))
        const name = el('div', it.name)
        name.append(el('code', it.models.map((m) => m.name).join(' · ') || '未声明模型'))
        b.append(
          el('small', slots[it.slot] ?? it.slot),
          name,
          el('small', worn.includes(id) ? '穿戴中' : '备选'),
          el('b', selected.has(id) ? '✓' : '＋'),
        )
        b.title = it.id + ' · #' + id
        list.append(b)
      }
    }
    box.append(
      el('b', troop.name),
      actions,
      list,
      el('small', '复制模型分件、已有 LOD、材质及 DDS。物品和兵种定义由你的 Agent 按需添加。'),
      submit,
    )
    draw()
    dialog(titles.kit, box)
  }
  $('inspector').addEventListener('studio-kit', (e) => kit(e.detail))
  function choices(c) {
    const groups = [
      c.item
        ? c.page === 'troop'
          ? ['kit']
          : ['full']
        : [
            'copy',
            'full',
            c.preferred && 'cut',
            'duplicate',
            c.one && c.preferred && 'rename',
            c.preferred && 'delete',
            c.page === 'material' && c.preferred && 'update',
          ],
      ['paste', 'new', 'save_as', 'material', 'dds', 'obj'],
      ['undo', 'redo', 'mod', 'agent'],
    ]
    if (!c.selected) groups[0] = []
    return groups.map((g) => g.filter(Boolean))
  }
  async function run(op) {
    hide()
    try {
      const c = context()
      if (!choices(c).flat().includes(op)) return
      const { pick, preferred, selected } = c
      if (op === 'agent') return $('copyAgent').click()
      if (op === 'kit')
        return kit(
          await invoke('preview', { selection: ctx.actor()?.selection ?? { troop: c.id } }),
        )
      if (['copy', 'full', 'cut'].includes(op)) return await copy(op, pick)
      if (op === 'mod') return await invoke('resource_input', { kind: 'mod' })
      const req = op === 'paste' ? await invoke('resource_clip', { request: null }) : { op, pick }
      if (op === 'dds' || op === 'obj') {
        req.file = await invoke('resource_input', { kind: op })
        if (!req.file) return
      }
      const same = op === 'paste' && req.source === (await invoke('agent_info')).module
      const target = op === 'paste' && !same && $('archive').value === '' ? '' : preferred
      const title = op === 'paste' ? titles[req.op] + ' · ' + titles.paste : titles[op]
      form(ctx, req, title, target, selected)
    } catch (e) {
      fail(e)
    }
  }
  function show(x, y) {
    menu.replaceChildren()
    for (const group of choices(context())) {
      if (menu.childElementCount) menu.append(el('hr'))
      for (const op of group) {
        const b = btn(titles[op], () => run(op))
        b.setAttribute('role', 'menuitem')
        b.dataset.op = op
        if (keys[op]) b.append(el('kbd', shortcut + keys[op]))
        menu.append(b)
      }
    }
    menu.hidden = false
    trigger.setAttribute('aria-expanded', 'true')
    menu.style.left = Math.max(6, Math.min(x, innerWidth - menu.offsetWidth - 8)) + 'px'
    menu.style.top = Math.max(6, Math.min(y, innerHeight - menu.offsetHeight - 8)) + 'px'
    menu.scrollTop = 0
  }
  trigger.onclick = () => {
    if (!menu.hidden) return hide()
    const r = trigger.getBoundingClientRect()
    show(r.left, r.bottom + 4)
  }
  $('list').oncontextmenu = (e) => {
    e.preventDefault()
    const row = e.target.closest('[data-index]')
    if (row && !row.classList.contains('active')) row.click()
    show(e.clientX, e.clientY)
  }
  window.addEventListener('pointerdown', (e) => {
    if (!menu.contains(e.target) && !trigger.contains(e.target)) hide()
  })
  window.addEventListener('blur', hide)
  window.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') hide()
    if (
      !library() ||
      $('modal').open ||
      e.target.closest('input,select,textarea,[contenteditable]') ||
      e.altKey ||
      !(e.metaKey || e.ctrlKey)
    )
      return
    const key = (e.shiftKey ? '⇧' : '') + e.key.toUpperCase()
    const op = Object.keys(keys).find((k) => keys[k] === key)
    if (!op || e.repeat || !choices(context()).flat().includes(op)) return
    e.preventDefault()
    run(op)
  })
}
