/*
 * [INPUT]: 当前 MOD 的索引、检查结果、任务进度与页面跳转
 * [OUTPUT]: 按类型分组的资源诊断面板，支持进度、取消、复查与缺失帧定位
 * [POS]: 桌面端完整性检查入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
const $ = (id) => document.getElementById(id)
const uses = { default: '默认', carry: '背负', projectile: '飞行', inventory: '库存' }
const labels = {
  archive: '资源包无法解析',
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
    case 'archive':
      return [row.file + ' · ' + row.error]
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
let nextScan = 0
async function scan(invoke, controls) {
  const id = ++nextScan
  const meter = document.createElement('progress')
  meter.setAttribute('aria-label', '深度检查进度')
  const count = document.createElement('span')
  count.textContent = '准备检查…'
  const stop = document.createElement('button')
  stop.className = 'soft'
  stop.textContent = '取消检查'
  controls.replaceChildren(meter, count, stop)

  const cancel = () => {
    if (stop.disabled) return
    stop.disabled = true
    stop.textContent = '正在取消…'
    invoke('scan_progress', { id, cancel: true }).catch(() => {})
  }
  stop.onclick = cancel
  $('modal').addEventListener('close', cancel)
  const timer = setInterval(async () => {
    const status = await invoke('scan_progress', { id, cancel: false }).catch(() => null)
    if (!status?.total) return
    meter.max = status.total
    meter.value = status.done
    count.textContent = '已检查 ' + status.done + ' / ' + status.total + ' 项'
  }, 120)
  try {
    return await invoke('diagnostics', { deep: true, id })
  } finally {
    clearInterval(timer)
    $('modal').removeEventListener('close', cancel)
  }
}

export async function openChecks(data, invoke, go, dialog) {
  const panel = document.createElement('div')
  panel.className = 'checks'
  dialog('资源检查', panel)
  panel.textContent = '正在检查引用和兵种默认装备…'
  const info = document.createElement('p')
  const note = document.createElement('p')
  note.className = 'subtle'
  note.textContent = '未解析材质和空网格可能用于脚本或占位。点击条目可以定位，检查不会修改文件。'
  const controls = document.createElement('div')
  controls.className = 'scanControls'
  const button = document.createElement('button')
  button.className = 'soft'
  button.textContent = '深度检查网格、贴图与动画'
  controls.append(button)

  function show(report) {
    info.textContent = report.mesh_count + ' 个网格 · ' + report.dds_count +
      ' 个 DDS · ' + report.animation_count + ' 段动画'
    panel.replaceChildren(info, note, controls)
    const groups = entries(report, data)
    for (const [name, rows] of groups) panel.append(details(name, rows, go))
    if (!groups.size) panel.append('未发现异常')
  }

  button.onclick = async () => {
    const start = performance.now()
    const status = document.createElement('span')
    try {
      const report = await scan(invoke, controls)
      show(report)
      button.textContent = '重新检查'
      const ms = Math.round(performance.now() - start)
      status.textContent = '深度检查完成 · ' + (ms < 1000 ? ms + ' 毫秒' : (ms / 1000).toFixed(2) + ' 秒')
    } catch (e) {
      status.textContent = String(e)
    } finally {
      controls.replaceChildren(button, status)
    }
  }
  try {
    show(await invoke('diagnostics', { deep: false }))
  } catch (e) {
    panel.textContent = String(e)
  }
}
