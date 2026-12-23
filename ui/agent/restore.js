/*
 * [INPUT]: 重新扫描前后的资源目录、当前资源与手动选集
 * [OUTPUT]: 能按来源和名称唯一匹配的新编号，重名或缺件时返回空值
 * [POS]: 外部 Agent 写入后恢复工作位置，避免沿用过期的索引编号
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
const entries = {
  mesh: (d) => d.meshes,
  material: (d) => d.materials,
  texture: (d) => d.textures,
  troop: (d) => d.roster.troops,
  item: (d) => d.roster.items,
}
function key(data, entry) {
  const source = data.summary.archives[entry.source]
  if (entry.id != null) return JSON.stringify([entry.id, entry.name])
  if (source) return JSON.stringify([source.origin, source.file, entry.name])
  return JSON.stringify([entry.origin, entry.folder, entry.file, entry.name])
}

export function restoreSelection(before, after, { page, id, ids, explicit }) {
  if (!before || id < 0 || !entries[page]) return null
  const rows = entries[page](before)
  const manual = page === 'mesh' && explicit
  const wanted = manual ? ids : [id]
  const keys = wanted.map((i) => key(before, rows[i]))
  const matches = new Map(keys.map((k) => [k, null]))
  if (matches.size !== keys.length) return null
  entries[page](after).forEach((row, i) => {
    const k = key(after, row)
    if (matches.has(k)) matches.set(k, matches.get(k) === null ? i : -1)
  })
  const found = keys.map((k) => matches.get(k))
  if (found.some((i) => i == null || i < 0)) return null
  return { page, id: found[wanted.indexOf(id)], ids: manual ? found : [] }
}
