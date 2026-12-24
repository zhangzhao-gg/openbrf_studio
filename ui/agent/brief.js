/*
 * [INPUT]: 桌面实际程序路径与项目目录、通用 Skill、当前资源和试穿或独立模型状态
 * [OUTPUT]: 可供本机 Agent 直接使用的只读命令、结构化选择数据及完整说明
 * [POS]: 复制按钮和调用预览共用的纯函数，不读写文件或剪贴板
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
const types = { mesh: '网格', material: '材质', texture: '贴图', troop: '兵种', item: '装备' }
const number = (id) => '#' + id
const archive = (data, entry) => data.summary.archives[entry.source]?.file

function meshSelection({ data, ids, material }) {
  const meshes = ids.map((index) => {
    const m = data.meshes[index]
    return { index, name: m.name, archive: archive(data, m), material: m.material }
  })
  return {
    details: { meshes, previewMaterial: material },
    args: ['inspect', ...ids.flatMap((id) => ['--mesh', number(id)])],
    name: meshes.length > 1 ? meshes.length + ' 个网格' : meshes[0].name,
  }
}

function actorSelection({ data, page, id, actor }) {
  const { selection = {}, pose } = actor ?? {}
  const entry = data.roster[page === 'item' ? 'items' : 'troops'][id]
  const args = [page, String(id)]
  if (page === 'item' && selection.wearer == null && selection.bare != null)
    args.push('--wearer', selection.bare ? 'none' : 'base')
  for (const key of ['wearer', 'hand', 'seed', 'face', 'skin']) {
    if (selection[key] != null) args.push('--' + key, String(selection[key]))
  }
  for (const [slot, item] of Object.entries(selection.overrides ?? {}))
    args.push('--set', slot + '=' + (item ?? 'none'))
  return {
    name: entry.name,
    args,
    details: { name: entry.name, internalId: entry.id, selection, pose },
  }
}

function assetSelection({ data, page, id, texture, layer }) {
  const material = page === 'material'
  const entry = (material ? data.materials : data.textures)[id]
  const details = {
    name: entry.name,
    archive: archive(data, entry),
    file: entry.file,
    layer,
    displayedTexture: texture,
  }
  const frame = entry.frames?.indexOf(texture) ?? -1
  const args = ['list', material ? 'materials' : 'textures', number(id)]
  if (!material && entry.file && !entry.frames?.length)
    return { name: entry.name, details, args: ['texture', number(id)] }
  if (frame >= 0) {
    details.frame = frame
    return { name: entry.name, details, args: ['texture', number(id), '--frame', String(frame)] }
  }
  return { name: entry.name, details, args }
}

function describe(state) {
  const { data, page, id } = state
  if (id == null || id < 0)
    return { label: data.summary.module, args: ['scan'], selection: { page: 'project' } }
  const handler = {
    mesh: meshSelection,
    material: assetSelection,
    texture: assetSelection,
    item: actorSelection,
    troop: actorSelection,
  }
  const { name, args, details } = handler[page](state)
  const label = page === 'mesh' && state.ids.length > 1 ? name : types[page] + ' · ' + name
  return { label, args, selection: { page, active: id, ...details } }
}

// 资源名称只出现在结构化数据中。命令按参数逐个引用，空格、单引号、# 和 $ 均保持原义。
function quote(value, windows) {
  if (/^[a-zA-Z0-9_./=:-]+$/.test(value)) return value
  return "'" + value.replaceAll("'", windows ? "''" : "'\\''") + "'"
}
export function commandLine(argv, windows) {
  return (windows ? '& ' : '') + argv.map((v) => quote(v, windows)).join(' ')
}
function fenced(language, body) {
  const longest = body.match(/`+/g)?.reduce((n, s) => Math.max(n, s.length), 2) ?? 2
  const fence = '`'.repeat(longest + 1)
  return [fence + language, body, fence].join('\n')
}

export function makeBrief(runtime, state) {
  const { skill, program, module, game, platform, version } = runtime
  if (!module || !state?.data) return { label: '通用 Skill', text: skill }
  const { label, args, selection } = describe(state)
  const argv = [program, '--module', module]
  if (game) argv.push('--game', game)
  argv.push('--json', ...args)
  const windows = platform === 'windows'
  const command = commandLine(argv, windows)
  const context = JSON.stringify({ program, module, game, platform, version, selection })
  const text =
    [
      skill.trimEnd(),
      '## 当前选择',
      '这是本机资源的只读快照。按下面的命令核对磁盘内容，忽略尚未写入的临时预览。',
      fenced('json', context),
      fenced(windows ? 'powershell' : 'sh', command),
    ].join('\n\n') + '\n'
  return { label, text, command, argv, selection }
}
