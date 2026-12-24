/*
 * [INPUT]: 合成目录、当前选择与临时试穿状态
 * [OUTPUT]: 无试穿、本机只读调用、命令行引用、通用 Skill 隔离和选集重扫定位断言
 * [POS]: 无需 WebView 或游戏文件的 Agent 接口回归测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import test from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { makeBrief, commandLine } from '../ui/agent/brief.js'
import { restoreSelection } from '../ui/agent/restore.js'

const skill = readFileSync(new URL('../skills/openbrf-studio/SKILL.md', import.meta.url), 'utf8')
const runtime = {
  program: "/opt/O'Brien Studio",
  module: '/mods/试验 $1',
  game: '/Game Files',
  platform: 'macos',
  version: 'test',
  skill,
}
const data = {
  summary: {
    module: '试验 $1',
    archives: [
      { file: 'set.brf', origin: 'mod' },
      { file: 'set.brf', origin: 'base' },
    ],
  },
  meshes: [
    { source: 0, name: 'coat', material: 'blue' },
    { source: 0, name: 'coat.1', material: 'gold' },
  ],
  materials: [{ source: 0, name: 'blue' }],
  textures: [{ source: 0, name: 'water', frames: [9, null, 7] }],
  roster: { items: [{ id: 'itm_coat', name: '甲' }], troops: [{ id: 'trp_guard', name: '近卫' }] },
}
const brief = (page, extra = {}) => makeBrief(runtime, { data, page, id: 0, ...extra })
const tail = (result) => result.argv.slice(result.argv.indexOf('--json') + 1)

test('未打开项目时复制通用正文，里面没有本机路径或临时选择', () => {
  const result = makeBrief({ ...runtime, module: null })
  assert.equal(result.text, skill)
  assert.equal(result.text.includes(runtime.program), false)
  assert.equal(result.command, undefined)
})

test('装备无试穿和基础体型可独立复现', () => {
  for (const [bare, value] of [[true, 'none'], [false, 'base']]) {
    const actor = { selection: { bare, wearer: null } }
    assert.deepEqual(tail(brief('item', { actor })), ['item', '0', '--wearer', value])
  }
})

test('网格查询精确匹配手选顺序，不隐式展开组或应用变更', () => {
  const b = brief('mesh', { ids: [1, 0] })
  assert.deepEqual(tail(b), ['inspect', '--mesh', '#1', '--mesh', '#0'])
  assert.deepEqual(
    b.selection.meshes.map((m) => m.name),
    ['coat.1', 'coat'],
  )
  assert.equal(b.selection.active, 0)
  assert.equal(b.argv.includes('--apply'), false)
  assert.ok(b.text.startsWith(skill))
  assert.equal(b.command.includes('coat'), false)
  assert.deepEqual(tail(brief('mesh', { id: -1, ids: [] })), ['scan'])
})

test('从组合切回单件后只交接当前网格，重扫不会带回其他分件', () => {
  const selection = { page: 'mesh', id: 1, ids: [1], explicit: true }
  assert.deepEqual(tail(brief('mesh', selection)), ['inspect', '--mesh', '#1'])
  const next = { ...data, meshes: [data.meshes[1]] }
  assert.deepEqual(restoreSelection(data, next, selection), { page: 'mesh', id: 0, ids: [0] })
  assert.deepEqual(restoreSelection(data, next, { ...selection, explicit: false }), {
    page: 'mesh',
    id: 0,
    ids: [],
  })
})

test('材质带通道，序列贴图按正在显示的图像定位原始帧号', () => {
  const m = brief('material', { layer: 'normal', texture: 4 })
  assert.deepEqual(tail(m), ['list', 'materials', '#0'])
  assert.equal(m.selection.layer, 'normal')
  assert.equal(m.selection.archive, 'set.brf')
  assert.deepEqual(tail(brief('texture', { texture: 7 })), ['texture', '#0', '--frame', '2'])
  assert.deepEqual(tail(brief('texture')), ['list', 'textures', '#0'])
  const copy = structuredClone(data)
  copy.textures[0] = { name: 'cloth', file: 'cloth.dds' }
  assert.deepEqual(tail(brief('texture', { data: copy })), ['texture', '#0'])
})

test('兵种与试穿参数保留零编号、手持状态和清空的装备槽', () => {
  const actor = { selection: { wearer: 0, skin: 0, hand: 'none', overrides: { head: null, feet: 0 } } }
  assert.deepEqual(tail(brief('item', { actor })), [
    'item',
    '0',
    '--wearer',
    '0',
    '--hand',
    'none',
    '--skin',
    '0',
    '--set',
    'head=none',
    '--set',
    'feet=0',
  ])
  assert.deepEqual(tail(brief('troop', { actor: { selection: { seed: 3, face: 1 } } })), [
    'troop',
    '0',
    '--seed',
    '3',
    '--face',
    '1',
  ])
})

test(
  'POSIX shell 可无损传递路径中的引号、美元、中文和网格编号',
  { skip: process.platform === 'win32' },
  () => {
    const values = [
      runtime.program,
      runtime.module,
      runtime.game,
      '#0',
      'a $HOME & (b)',
      '空 白',
      'x;y',
      '',
    ]
    const command = commandLine(
      [process.execPath, '-e', 'process.stdout.write(JSON.stringify(process.argv.slice(1)))', ...values],
      false,
    )
    assert.deepEqual(JSON.parse(execFileSync('/bin/sh', ['-c', command], { encoding: 'utf8' })), values)
  },
)

test('PowerShell 按单个参数引用可执行文件、路径和编号', () => {
  const cmd = commandLine(
    ['C:\\Program Files\\app.exe', '--module', "D:\\O'Brien $x", 'inspect', '--mesh', '#4'],
    true,
  )
  assert.equal(cmd, "& 'C:\\Program Files\\app.exe' --module 'D:\\O''Brien $x' inspect --mesh '#4'")
})

test('重新扫描按来源定位，索引移动后仍保留选中顺序和活动分件', () => {
  const next = structuredClone(data)
  next.meshes.unshift({ source: 1, name: 'coat' })
  const state = { page: 'mesh', id: 1, ids: [0, 1], explicit: true }
  assert.deepEqual(restoreSelection(data, next, state), { page: 'mesh', id: 2, ids: [1, 2] })
  next.meshes.push({ source: 0, name: 'coat' })
  assert.equal(restoreSelection(data, next, state), null)
  next.meshes = []
  assert.equal(restoreSelection(data, next, state), null)
})
