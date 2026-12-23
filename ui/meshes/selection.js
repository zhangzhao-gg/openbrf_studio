/*
 * [INPUT]: 同源分件、精度层级、筛选顺序和可选的启动网格编号
 * [OUTPUT]: 网格选集、活动分件、范围锚点和同级切换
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
  // 搜索自动预览第一项，第一次点选从空集开始，避免无意带入其他模型。
  function preview(id) {
    single(id)
    explicit = false
  }
  function focus(id) {
    if (!ids.has(id)) return
    current = anchor = id
  }
  function toggle(id) {
    const next = new Set(explicit ? ids : [])
    if (!next.delete(id)) next.add(id)
    const fallback = next.has(current) ? current : ([...next].at(-1) ?? -1)
    replace(next, next.has(id) ? id : fallback)
  }
  function choose(id, visible, event = {}) {
    const add = event.metaKey || event.ctrlKey
    if (event.shiftKey) {
      const from = visible.indexOf(anchor),
        to = visible.indexOf(id)
      if (from < 0 || to < 0) return toggle(id)
      const next = new Set(add ? ids : [])
      for (let i = Math.min(from, to); i <= Math.max(from, to); i++) next.add(visible[i])
      return replace(next, id, anchor)
    }
    toggle(id)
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
    const { sameLevel, whole, piece } = describe()
    if (!sameLevel || !target) return null
    const selected = new Set([...ids].map((id) => index.get(id).piece))
    const next = target.parts.filter(([key]) => whole || selected.has(key))
    if (!next.length || (!whole && next.length !== ids.size)) return null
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
    get checked() {
      return explicit ? ids.size : 0
    },
    get ids() {
      return ids
    },
    get current() {
      return current
    },
  }
}
