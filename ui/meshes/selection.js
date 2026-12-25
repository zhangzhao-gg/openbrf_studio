/*
 * [INPUT]: 同源分件、精度层级、筛选顺序和可选的启动网格编号
 * [OUTPUT]: 单击替换、Shift 连选、活动分件定位和同级切换
 * [POS]: 左栏、属性栏与视口共用的选择状态
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
function indexFamilies(families) {
  const index = new Map()
  for (const family of families) {
    for (const level of family.levels) {
      for (const [piece, id] of level.parts) index.set(id, { family, level, piece })
    }
  }
  return index
}

export function createSelection(families = [], initial = []) {
  const index = indexFamilies(families)
  let ids = new Set(),
    current = -1,
    anchor = -1,
    explicit = false

  function replace(next, focus, start = focus) {
    explicit = next.size > 0
    ids = next
    current = focus
    anchor = start
  }
  function single(id) {
    replace(new Set(id < 0 ? [] : [id]), id)
  }
  // 搜索时首行随结果更新，手动选择后允许换筛选条件继续挑选。
  function preview(id) {
    single(id)
    explicit = false
  }
  function focus(id) {
    if (!ids.has(id)) return
    current = anchor = id
  }
  function toggle(id) {
    const next = new Set(ids)
    if (!next.delete(id)) next.add(id)
    const fallback = next.has(current) ? current : ([...next].at(-1) ?? -1)
    replace(next, next.has(id) ? id : fallback)
  }
  function choose(id, visible, event = {}) {
    const add = event.metaKey || event.ctrlKey
    const from = event.shiftKey ? visible.indexOf(anchor) : -1
    const to = from < 0 ? -1 : visible.indexOf(id)
    if (to < 0) return add ? toggle(id) : single(id)

    // 始终用首次点选的行作为起点，反向缩短范围时也不移动它。
    const next = new Set(add ? ids : [])
    for (let i = Math.min(from, to); i <= Math.max(from, to); i++) next.add(visible[i])
    replace(next, id, anchor)
  }

  // 只在当前同级分件间推断整组。手选的跨包、跨级组合保持原样。
  function describe() {
    const hit = index.get(current)
    if (!hit) return {}
    const { family, level, piece } = hit
    const sameLevel = [...ids].every((id) => index.get(id)?.level === level)
    const whole = sameLevel && ids.size === level.parts.length
    return { family, level, piece, sameLevel, whole }
  }
  function group() {
    const { level } = describe()
    if (!level) return
    replace(new Set(level.parts.map(([, id]) => id)), current)
  }
  function atLevel(target) {
    const { sameLevel, whole, piece, level } = describe()
    if (!sameLevel || !target) return null
    // 整组按目标层级显示。部分选择只允许两边都能唯一对应的分件。
    let next = target.parts
    if (!whole) {
      const selected = new Set([...ids].map((id) => index.get(id).piece))
      const matches = (parts) => parts.filter(([key]) => selected.has(key))
      next = matches(target.parts)
      if (matches(level.parts).length !== ids.size || next.length !== ids.size) return null
      if (selected.size !== ids.size || new Set(next.map(([key]) => key)).size !== ids.size) return null
    }
    if (!next.length) return null
    const active = next.find(([key]) => key === piece) ?? next[0]
    return { ids: new Set(next.map(([, id]) => id)), current: active[1] }
  }
  function switchLevel(target) {
    const next = atLevel(target)
    if (next) replace(next.ids, next.current)
  }
  if (initial.length) replace(new Set(initial), initial[0])
  return {
    single,
    preview,
    choose,
    focus,
    describe,
    group,
    atLevel,
    switchLevel,
    get explicit() {
      return explicit
    },
    get ids() {
      return ids
    },
    get current() {
      return current
    },
  }
}
