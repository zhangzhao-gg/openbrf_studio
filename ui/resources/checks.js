/*
 * [INPUT]: 当前 MOD 的索引、检查结果与页面跳转
 * [OUTPUT]: 按类型分组的资源诊断面板，支持缺失帧定位
 * [POS]: 桌面端完整性检查入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
const $ = (id) => document.getElementById(id)
const uses = { default: '默认', carry: '背负', projectile: '飞行', inventory: '库存' }
const labels = {
  missing_mesh: '模型缺失',
  loadout: '穿戴提示',
  missing_dds: '贴图未匹配',
  missing_frame: '序列缺帧',
  geometry: '网格异常',
  animation: '动作异常',
  texture: '贴图解码失败',
}
function describe(row, data) {
  const r = data.roster
  switch (row.type) {
    case 'missing_mesh':
      return [
        r.items[row.item].name +
          '  #' +
          row.item +
          ' · ' +
          (uses[row.role] ?? row.role) +
          ' → ' +
          row.model,
        'item',
        row.item,
      ]
    case 'loadout':
      return [
        r.troops[row.troop].name + '  #' + row.troop + ' · ' + row.warnings.join('，'),
        'troop',
        row.troop,
      ]
    case 'missing_frame':
      return [row.name + '_' + row.frame + '.dds', 'texture', row.index]
    case 'missing_dds':
      return [
        row.material + ' → ' + row.name,
        'material',
        data.materials.findIndex((m) => m.name === row.material),
      ]
    case 'geometry':
      return [data.meshes[row.mesh].name + ' · ' + row.error, 'mesh', row.mesh]
    case 'texture':
      return [row.file + ' · ' + row.error, 'texture', row.index]
    case 'animation':
      return [data.animations[row.index].name + ' · ' + row.error]
  }
}
function entries(report, data) {
  const groups = new Map()
  function push(key, line) {
    if (!groups.has(key)) groups.set(key, [])
    groups.get(key).push(line)
  }
  for (const item of report.issues) push(labels[item.type], describe(item, data))
  for (const item of [...report.missing_packages, ...report.warnings]) push('加载提示', [item])
  for (const id of report.unmatched_texture_ids)
    push('贴图定义缺文件', [data.textures[id].name, 'texture', id])
  for (const id of report.unresolved_mesh_ids) {
    const m = data.meshes[id]
    push('未解析材质', [m.name + ' → ' + m.material, 'mesh', id])
  }
  for (const id of report.empty_mesh_ids) push('空网格', [data.meshes[id].name, 'mesh', id])
  return groups
}
function details(title, items, go) {
  const group = document.createElement('details')
  const heading = document.createElement('summary')
  heading.textContent = title + ' · ' + items.length
  group.append(heading)
  group.ontoggle = () => {
    if (!group.open || group.childElementCount > 1) return
    for (const [label, page, id] of items) {
      const jump = page && id >= 0
      const item = document.createElement(jump ? 'button' : 'p')
      item.textContent = label + (jump ? '  ↗' : '')
      if (jump)
        item.onclick = () => {
          $('modal').close()
          go(page, id)
        }
      group.append(item)
    }
  }
  return group
}
export async function openChecks(data, invoke, go, dialog) {
  const panel = document.createElement('div')
  panel.className = 'checks'
  dialog('资源检查', panel)
  async function run(deep) {
    panel.textContent = deep ? '正在解码全部网格、贴图和骨骼动作…' : '正在检查引用和兵种默认装备…'
    try {
      const report = await invoke('diagnostics', { deep })
      const info = document.createElement('p')
      info.textContent =
        report.mesh_count +
        ' 个网格 · ' +
        report.dds_count +
        ' 个 DDS · ' +
        report.animation_count +
        ' 段动画'
      const note = document.createElement('p')
      note.className = 'subtle'
      note.textContent = '未解析材质和空网格可能用于脚本或占位。点击条目可以定位，检查不会修改文件。'
      const button = document.createElement('button')
      button.className = 'soft'
      button.textContent = deep ? '已检查全部基础网格、贴图和动画' : '深度检查网格、贴图与动画'
      button.disabled = deep
      button.onclick = () => run(true)
      panel.replaceChildren(info, note, button)
      for (const [name, rows] of entries(report, data)) panel.append(details(name, rows, go))
      if (panel.childElementCount === 3) panel.append('未发现异常')
    } catch (e) {
      panel.textContent = String(e)
    }
  }
  await run(false)
}
