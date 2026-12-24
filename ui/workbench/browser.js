/*
 * [INPUT]: 资源快照、启动兵种或资源选集、页面控件与选择回调
 * [OUTPUT]: 统一搜索、单击与 Shift 连选、跨页定位、键盘导航与当前选择快照
 * [POS]: 工作区左栏
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import { createSelection } from '../meshes/selection.js'
const $ = (id) => document.getElementById(id)
export const slots = {
  head: '头部',
  body: '身体',
  hands: '手部',
  feet: '腿部',
  melee: '近战',
  ranged: '远程',
  ammo: '弹药',
  shield: '盾牌',
  horse: '坐骑',
  other: '其他',
  face: '面部',
  hair: '发型',
  beard: '胡须',
}
export const kinds = [
  '未分类',
  '坐骑',
  '单手武器',
  '双手武器',
  '长杆武器',
  '箭',
  '弩矢',
  '盾牌',
  '弓',
  '弩',
  '投掷武器',
  '货物',
  '头盔',
  '护甲',
  '靴子',
  '手套',
  '手枪',
  '火枪',
  '弹药',
  '动物',
  '书籍',
]
const hasLod = (mesh) => /\.lod\d+(?:\.\d+)?$/i.test(mesh?.name)
const isAsset = (page) => ['mesh', 'material', 'texture'].includes(page)
const names = {
  mesh: '资源浏览器',
  material: '材质库',
  texture: '贴图库',
  item: '装备列表',
  troop: '兵种列表',
}
const sources = { mod: '模组', base: '本体', all: '全部' }
const tabs = {
  mesh: sources,
  material: sources,
  texture: sources,
  item: { all: '全部', weapon: '武器', armor: '防具' },
  troop: { unit: '士兵', hero: '英雄', all: '全部' },
}
const prompts = {
  material: '搜索材质、着色器、贴图',
  texture: '搜索贴图、DDS 文件、BRF',
  mesh: '搜索网格、材质、BRF',
  item: '搜索装备、模型、编号',
  troop: '搜索兵种、阵营、编号',
}
const defaultScope = { mesh: 'mod', material: 'mod', texture: 'mod', item: 'all', troop: 'unit' }
export const normalize = (s) => String(s).toLowerCase().replace(/\s+/g, '')
export function createBrowser(onSelect, icon) {
  const box = $('list')
  const memory = {}
  let data,
    roster,
    groups,
    page,
    scope,
    libraryPage = 'mesh',
    filtered = [],
    selected = -1,
    selection,
    height = 35
  function load(next, restored) {
    data = next
    roster = data.roster
    const initial = data.initial_meshes ?? restored?.ids ?? []
    selection = createSelection(data.mesh_families, initial)
    if (restored) selection.focus(restored.id)
    $('lod').checked = false
    groups = {
      mesh: data.meshes,
      material: data.materials,
      texture: data.textures,
      item: roster.items,
      troop: roster.troops,
    }
    libraryPage = ['mesh', 'material', 'texture'].find((k) => groups[k].length) ?? 'mesh'
    for (const b of $('pages').children)
      b.disabled = !groups[b.dataset.page === 'mesh' ? libraryPage : b.dataset.page].length
    for (const b of $('assetKind').children) b.disabled = !groups[b.value].length
    for (const k of Object.keys(memory)) delete memory[k]
    page = null
    if (selection.explicit) {
      const { family, sameLevel } = selection.describe()
      $('lod').checked = initial.some((i) => hasLod(data.meshes[i]))
      memory.mesh = { scope: 'all', selected: selection.current, q: sameLevel ? family.name : '' }
      return go('mesh')
    }
    if(data.initial_actor)return go(data.initial_actor.page,data.initial_actor.id)
    if (restored) return go(restored.page, restored.id)
    const example = roster.troops.find(
      (t) =>
        !(t.flags & 0x30) &&
        t.level > 0 &&
        t.guaranteed.includes('body') &&
        t.inventory.some((i) => roster.items[i]?.kind === 17) &&
        t.inventory.some((i) => roster.items[i]?.slot === 'head'),
    )
    if (example && data.skeletons.length) go('troop', example.index)
    else go(libraryPage)
  }
  function go(to, id) {
    if (page) memory[page] = { scope, q: $('search').value, pack: $('archive').value, selected }
    page = to
    const prior = memory[to]
    const asset = isAsset(page)
    if (asset) libraryPage = page
    $('assetKind').hidden = !asset
    $('assetKind').value = libraryPage
    height = asset ? 35 : 49
    for (const b of $('pages').children)
      b.classList.toggle('active', b.dataset.page === (asset ? 'mesh' : page))
    $('listTitle').textContent = names[page]
    $('search').placeholder = prompts[page]
    const mesh = page === 'mesh'
    for (const id of ['lodRow', 'selectionHint']) $(id).hidden = !mesh
    $('clearMeshes').hidden = true
    box.setAttribute('aria-multiselectable', String(mesh))
    box.setAttribute('aria-label', names[page])
    $('search').value = id == null ? (prior?.q ?? '') : ''
    const scope0 =
      asset && !groups[page].some((m) => assetOrigin(m) === 'mod') ? 'all' : defaultScope[page]
    const target = id == null ? prior?.selected : id
    if (id != null && page === 'mesh' && hasLod(groups.mesh[id])) $('lod').checked = true
    const start =
      id == null
        ? (prior?.scope ?? scope0)
        : page === 'troop'
          ? groups.troop[id]?.flags & 16
            ? 'hero'
            : 'unit'
          : 'all'
    const restore = mesh && id == null && prior && selection.explicit
    setScope(start, id == null ? prior?.pack : '', target, restore ? 'restore' : 'open')
  }
  function setScope(value, pack = '', id, action) {
    scope = value
    $('scope').replaceChildren(
      ...Object.entries(tabs[page]).map(([key, name]) => {
        const b = document.createElement('button')
        b.textContent = name
        b.classList.toggle('active', scope === key)
        b.onclick = () => setScope(key)
        return b
      }),
    )
    const combo = $('archive')
    combo.replaceChildren(
      new Option(isAsset(page) ? '所有资源包' : page === 'item' ? '全部类型' : '全部阵营', ''),
    )
    if (isAsset(page)) {
      const sources = new Set(groups[page].filter(inScope).map((m) => m.source))
      if (sources.has(null)) combo.add(new Option('独立 DDS 文件', '-1'))
      data.summary.archives.forEach((a, i) => {
        if (sources.has(i)) combo.add(new Option(a.file, String(i)))
      })
    }
    if (page === 'troop') for (const f of roster.factions) combo.add(new Option(f.name, String(f.index)))
    if (page === 'item')
      kinds.forEach((k, i) => {
        if (roster.items.some((it) => it.kind === i && inScope(it))) combo.add(new Option(k, String(i)))
      })
    combo.value = pack ?? ''
    filter(id, action)
  }
  function assetOrigin(m) {
    return m.origin ?? data.summary.archives[m.source]?.origin
  }
  function inScope(m) {
    if (scope === 'all') return true
    if (isAsset(page)) return assetOrigin(m) === scope
    if (page === 'troop') return !!(m.flags & 16) === (scope === 'hero')
    return scope === 'weapon'
      ? ['melee', 'ranged', 'ammo', 'shield'].includes(m.slot)
      : m.kind >= 12 && m.kind <= 15
  }
  function searchText(m) {
    if (isAsset(page))
      return [
        m.name,
        m.material,
        m.shader,
        m.file,
        ...(m.maps ?? []),
        data.summary.archives[m.source]?.file,
      ]
    const extra =
      page === 'item'
        ? [kinds[m.kind], ...m.models.map((x) => x.name)]
        : [roster.factions[m.faction]?.name]
    return [m.id, m.label, m.name, ...extra]
  }
  function filter(target, action = 'filter') {
    const q = normalize($('search').value),
      pack = $('archive').value
    filtered = []
    groups[page].forEach((m, i) => {
      if (!inScope(m)) return
      const group = isAsset(page) ? (m.source ?? -1) : page === 'troop' ? m.faction : m.kind
      if (pack !== '' && group !== Number(pack)) return
      if (page === 'mesh' && !$('lod').checked && hasLod(m)) return
      if (
        q &&
        String(i) !== q.replace(/^#/, '') &&
        !searchText(m).some((s) => s && normalize(s).includes(q))
      )
        return
      filtered.push(i)
    })
    $('count').textContent = filtered.length.toLocaleString()
    $('spacer').style.height = filtered.length * height + 'px'
    const at = Math.max(0, filtered.indexOf(target))
    box.scrollTop = Math.max(0, (at - 3) * height)
    if (page === 'mesh' && action === 'restore') return publish()
    if (page === 'mesh' && action === 'filter' && selection.explicit) return sync()
    choose(filtered[at] ?? -1)
  }
  function choose(id, event) {
    if (page !== 'mesh') {
      selected = id
      draw()
      return onSelect(page, id)
    }
    const alreadySingle = selection.ids.size === 1 && selection.current === id
    if (event) selection.choose(id, filtered, event)
    else selection.preview(id)
    if (event && alreadySingle && selection.ids.size === 1) return sync()
    publish()
  }
  function publish(keep = false) {
    selected = selection.current
    sync()
    onSelect('mesh', selected, selection, keep)
  }
  function sync() {
    const { level, whole } = selection.describe()
    const group = $('meshGroup')
    const count = level?.parts.length ?? 0
    group.hidden = count < 2
    group.disabled = !!whole
    group.textContent = (whole ? '已选整组' : '选整组') + ' · ' + count
    group.title = '选择同一个 BRF、同一精度的所有分件（G）'
    $('isolate').hidden = selection.ids.size < 2
    $('clearMeshes').hidden = !selection.explicit
    draw()
  }
  function reveal(keep = false) {
    const { level, family } = selection.describe()
    const visible = new Set(filtered)
    const missing = [...selection.ids].some((id) => !visible.has(id))
    if (!missing) return publish(keep)
    const first = selection.current
    const entry = groups.mesh[first]
    if (level?.lod != null || hasLod(entry)) $('lod').checked = true
    if ($('search').value) $('search').value = family?.name ?? entry.name
    const pack = $('archive').value
    if (!inScope(entry) || (pack && Number(pack) !== entry.source)) setScope('all', '', first)
    else filter(first)
    publish(keep)
  }
  function group() {
    if ($('meshGroup').hidden || $('meshGroup').disabled) return
    selection.group()
    reveal()
  }
  function isolate() {
    if (selection.current < 0) return
    selection.single(selection.current)
    reveal()
  }
  function focus(id) {
    if (page !== 'mesh' || !selection.ids.has(id)) return
    selection.focus(id)
    selected = id
    const index = filtered.indexOf(id)
    if (index >= 0) ensureVisible(index)
    sync()
  }
  function ensureVisible(i) {
    box.scrollTop = Math.max((i + 1) * height - box.clientHeight, Math.min(i * height, box.scrollTop))
  }
  $('clearMeshes').onclick = () => {
    selection.single(-1)
    publish()
    box.focus({ preventScroll: true })
  }
  $('meshGroup').onclick = group
  $('isolate').onclick = isolate
  $('meshLevel').onchange = () => {
    const { family } = selection.describe()
    if (!family) return
    selection.switchLevel(family.levels[Number($('meshLevel').value)])
    reveal(true)
  }
  function row(id, y) {
    const record = groups[page][id],
      b = document.createElement('button')
    const marked = page === 'mesh' ? selection.ids.has(id) : id === selected
    b.className = 'row ' + page
    b.classList.toggle('active', marked)
    b.classList.toggle('secondary', marked && id !== selected)
    b.id = 'option-' + id
    b.tabIndex = -1
    b.dataset.index = id
    b.style.top = y * height + 'px'
    b.style.height = height + 'px'
    b.setAttribute('role', 'option')
    b.setAttribute('aria-selected', String(marked))
    b.title = isAsset(page)
      ? record.name + ' / ' + (data.summary.archives[record.source]?.file ?? record.folder)
      : record.id + ' / ' + record.label
    b.onclick = (event) => {
      choose(id, event)
      box.focus({ preventScroll: true })
    }
    if (isAsset(page)) {
      b.innerHTML =
        '<i>' + icon({ mesh: 'cube', texture: 'picture', material: 'ball' }[page]) + '</i><span></span>'
      if (page === 'texture' && !record.file) b.classList.add('unresolved')
      b.lastChild.textContent = record.name
    } else {
      const faction = roster.factions[record.faction]
      b.innerHTML = '<i></i><span><b></b><code></code></span><small></small>'
      b.firstChild.style.background = faction?.color ?? '#8292a6'
      b.querySelector('b').textContent = record.name
      b.querySelector('code').textContent =
        (page === 'troop' ? (faction?.name ?? '未分配') : (kinds[record.kind] ?? '其他')) + '  ·  #' + id
      b.lastChild.textContent = page === 'troop' ? 'Lv.' + record.level : slots[record.slot]
    }
    return b
  }
  function draw() {
    const top = Math.max(0, Math.floor(box.scrollTop / height) - 2)
    const rows = filtered.slice(top, top + Math.ceil(box.clientHeight / height) + 5)
    $('spacer').replaceChildren(...rows.map((id, i) => row(id, top + i)))
    if (rows.includes(selected)) box.setAttribute('aria-activedescendant', 'option-' + selected)
    else box.removeAttribute('aria-activedescendant')
  }
  box.onscroll = draw
  new ResizeObserver(draw).observe(box)
  box.onkeydown = (e) => {
    if (page === 'mesh' && e.key.toLowerCase() === 'g' && !e.ctrlKey && !e.metaKey) return group()
    if (page === 'mesh' && e.key === 'Escape') return isolate()
    if (page === 'mesh' && e.code === 'Space' && filtered.includes(selected)) {
      e.preventDefault()
      if (!e.repeat) choose(selected, e)
      return
    }
    if (!['ArrowUp', 'ArrowDown'].includes(e.key)) return
    e.preventDefault()
    const i = filtered.indexOf(selected) + (e.key === 'ArrowDown' ? 1 : -1)
    if (filtered[i] === undefined) return
    ensureVisible(i)
    choose(filtered[i], e.shiftKey ? e : undefined)
  }
  $('archive').onchange = $('lod').onchange = $('search').oninput = () => filter()
  for (const b of $('pages').children)
    b.onclick = () => go(b.dataset.page === 'mesh' ? libraryPage : b.dataset.page)
  $('assetKind').onchange = () => go($('assetKind').value)
  return {
    load,
    go,
    group,
    focus,
    get location() {
      return {
        page,
        id: selected,
        explicit: page === 'mesh' && selection.explicit,
        ids: page === 'mesh' ? [...selection.ids] : [],
      }
    },
  }
}
