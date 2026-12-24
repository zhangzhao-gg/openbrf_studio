/*
 * [INPUT]: 编译表、装备方案与跨页定位回调
 * [OUTPUT]: 物品详情、无试穿选项、兵种装备、临时替换与资源反查
 * [POS]: 工作区右栏
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import { slots, kinds, normalize } from './browser.js'
const $ = (id) => document.getElementById(id)
const bodyName = (s) => ({ man: '男性', woman: '女性' })[s] ?? s
const headings = {
  default: '默认',
  inventory: '库存',
  projectile: '飞行',
  carry: '背负',
  unknown: '其他',
}
function el(tag, text, cls) {
  const node = document.createElement(tag)
  if (text != null) node.textContent = text
  if (cls) node.className = cls
  return node
}
function button(text, run, cls = 'link') {
  const b = el('button', text, cls)
  b.onclick = run
  return b
}
function select(entries, value, onchange) {
  const sel = el('select')
  for (const [k, v] of entries) sel.add(new Option(v, k))
  sel.value = value
  sel.onchange = () => onchange(sel.value)
  return sel
}
function header(title, subtitle) {
  const h = el('h3', title)
  if (subtitle != null) h.append(el('span', subtitle))
  return h
}
function row(label, ...controls) {
  const line = el('div', null, 'propRow')
  line.append(el('label', label), ...controls)
  return line
}
export function relations(root, records, go) {
  if (!records.length) return
  const list = el('div', null, 'relations')
  for (const r of records) {
    const b = button(r.name, () => go(r.index))
    b.title = r.id + ' · #' + r.index
    list.append(b)
  }
  root.append(list)
}

export function createInspector(library, { go, dialog, change }) {
  const { troops, items, factions, skins } = library.roster
  const panel = $('inspector')
  function update(slot, id) {
    change((s) => {
      s.overrides[slot] = id
    })
    $('modal').close()
  }
  function replace(slot, plan) {
    const list = el('div', null, 'choose')
    const input = el('input')
    input.type = 'search'
    input.placeholder = '搜索物品、编号、模型名'
    const results = el('div', null, 'replaceItems')
    const options = items.filter((it) => it.slot === slot)
    const fromInventory = plan.outfit.choices[slot] ?? []
    options.sort(
      (a, b) => Number(fromInventory.includes(b.index)) - Number(fromInventory.includes(a.index)),
    )
    function filter() {
      const q = normalize(input.value)
      results.replaceChildren()
      for (const it of options) {
        if (
          q &&
          ![it.index, it.id, it.name, it.label, ...it.models.map((m) => m.name)].some((v) =>
            normalize(v).includes(q),
          )
        )
          continue
        const b = button(it.name, () => update(slot, it.index))
        b.title = it.id
        b.append(el('code', (fromInventory.includes(it.index) ? '原库存  ' : '') + '#' + it.index))
        b.classList.toggle('active', plan.outfit.worn[slot] === it.index)
        results.append(b)
      }
      if (!results.childElementCount) results.append(el('p', '没有匹配装备'))
    }
    input.oninput = filter
    list.append(
      input,
      button('卸下此部位', () => update(slot, null)),
      results,
    )
    dialog('临时试穿 · ' + slots[slot], list)
    filter()
    input.focus()
  }
  function showTroop(plan) {
    const { troop, outfit, selection } = plan
    const intro = el('section', null, 'identity')
    intro.append(el('b', troop.name), el('code', troop.id))
    const faction = factions[troop.faction]?.name ?? '未知阵营'
    intro.append(
      el(
        'p',
        faction +
          '  ·  Lv.' +
          troop.level +
          '  ·  ' +
          bodyName(skins[troop.skin]?.name ?? '未知皮肤'),
      ),
    )
    const controls = el('div', null, 'actions')
    const random = button(
      '换一套',
      () =>
        change((s) => {
          s.seed++
          s.overrides = {}
        }),
      'soft',
    )
    random.title = '按库存中的可选装备生成另一套预览'
    random.disabled = !Object.values(outfit.choices).some((ids) => new Set(ids).size > 1)
    const reset = button('还原', () =>
      change((s) => {
        s.seed = 0
        s.face = 0
        s.overrides = {}
        s.hand = 'auto'
      }),
    )
    controls.append(random)
    if (troop.face[0] !== troop.face[1] && !/^0+$/.test(troop.face[1])) {
      const face = select(
        [
          [0, '脸型 A'],
          [1, '脸型 B'],
        ],
        selection.face,
        (v) =>
          change((s) => {
            s.face = Number(v)
          }),
      )
      face.setAttribute('aria-label', '兵种脸型')
      face.title = '预览兵种两组面部编码的端点'
      controls.append(face)
    }
    controls.append(reset)
    const edited = Object.keys(selection.overrides).length > 0
    panel.append(
      intro,
      controls,
      button(
        '选择要复制的装备…',
        () => panel.dispatchEvent(new CustomEvent('studio-kit', { detail: plan })),
        'kitButton',
      ),
      header('穿戴清单', edited ? '临时试穿' : '预览 ' + (selection.seed + 1)),
    )
    for (const key of [
      'head',
      'body',
      'hands',
      'feet',
      'melee',
      'ranged',
      'ammo',
      'shield',
      'horse',
    ]) {
      const id = outfit.worn[key],
        it = items[id]
      const ids = [...new Set(outfit.choices[key] ?? [])].filter((i) => items[i])
      const opt = ids.map((i) => [i, items[i].name])
      if (it && !ids.includes(id)) opt.unshift([id, it.name + ' ＊'])
      opt.push(['', '未装备'])
      const pick = select(opt, id ?? '', (v) => update(key, v === '' ? null : Number(v)))
      pick.setAttribute('aria-label', slots[key] + '装备')
      pick.title = it ? it.id + ' · #' + id : '从物品库试穿'
      const swap = button('＋', () => replace(key, plan), 'swap')
      swap.title = '从物品库试穿' + slots[key]
      const open = button('↗', () => go('item', id), 'jump')
      open.title = '打开装备详情'
      open.disabled = !it
      const line = row(slots[key], pick, swap, open)
      if (troop.guaranteed.includes(key)) {
        line.firstChild.className = 'required'
        line.firstChild.title = '兵种配置保证此类装备'
      }
      if (key in selection.overrides) line.classList.add('changed')
      panel.append(line)
    }
    panel.append(el('div', '金色标记为必带类型。试穿仅影响预览。', 'note'))
    const upgrades = troop.upgrades.map((i) => troops[i]).filter(Boolean)
    if (upgrades.length) panel.append(header('可升级为'))
    relations(panel, upgrades, (i) => go('troop', i))
  }
  function showItem(plan) {
    const item = items[plan.selection.item]
    const intro = el('section', null, 'identity')
    intro.append(
      el('b', item.name),
      el('code', item.id),
      el(
        'p',
        [kinds[item.kind] ?? '其他', item.weight + ' kg', item.price + ' 第纳尔'].join('  ·  '),
      ),
    )
    panel.append(intro)
    const users = troops.filter((t) => t.inventory.includes(item.index))
    const choices = [
      ['none', '无试穿'],
      ['', '基础体型'],
      ...users.map((t) => [t.index, t.name + '  #' + t.index]),
    ]
    panel.append(
      row(
        '试穿',
        select(choices, plan.outfit.bare ? 'none' : (plan.selection.wearer ?? ''), (v) =>
          change((s) => {
            s.bare = v === 'none'
            s.wearer = v === '' || s.bare ? null : Number(v)
            delete s.skin
          }, true),
        ),
      ),
    )
    if (skins.length > 1 && !plan.outfit.bare)
      panel.append(
        row(
          '体型',
          select(
            skins.map((s, i) => [i, bodyName(s.name)]),
            plan.outfit.skin,
            (v) =>
              change((s) => {
                s.skin = Number(v)
              }),
          ),
        ),
      )
    for (const m of item.models) {
      panel.append(header(headings[m.role] + '模型', m.parts.length + ' 部件'))
      if (!m.parts.length) panel.append(el('p', m.name + ' · 未匹配', 'warning'))
      for (const id of m.parts)
        panel.append(button(library.meshes[id].name, () => go('mesh', id), 'meshLink'))
    }

    panel.append(header('库存含此物品的兵种', users.length))
    relations(panel, users, (i) => go('troop', i))
  }
  function show(plan, title) {
    const y = panel.scrollTop
    const isTroop = !!plan.troop
    $('inspectorTitle').textContent = isTroop ? '兵种配置' : '装备详情'
    $('recordNum').textContent = '#' + (plan.selection.troop ?? plan.selection.item)
    panel.replaceChildren()
    if (isTroop) showTroop(plan)
    else showItem(plan)
    const details = el('details', null, 'parts')
    details.append(el('summary', '预览中的网格  ·  ' + plan.outfit.parts.length))
    for (const part of plan.outfit.parts) {
      const b = button(library.meshes[part.mesh].name, () => go('mesh', part.mesh), 'meshLink')
      b.title = slots[part.slot]
      details.append(b)
    }
    panel.append(details)
    panel.scrollTop = title ? 0 : y
  }
  return { show }
}
