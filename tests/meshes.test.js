/*
 * [INPUT]: 合成精度索引、位于不同坐标的三角面与共享贴图
 * [OUTPUT]: 默认勾选、范围锚点、LOD 切换、分件装配与释放的回归断言
 * [POS]: 不依赖游戏安装或 WebGL 上下文的网格预览测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import test from 'node:test'
import assert from 'node:assert/strict'
import { createSelection } from '../ui/meshes/selection.js'
import { assemble, unionBounds } from '../ui/meshes/assembly.js'
import { createAssets } from '../ui/scene/assets.js'

const levels = [
  {
    lod: null,
    parts: [
      [null, 7],
      [1, 9],
      [10, 15],
    ],
  },
  {
    lod: 1,
    parts: [
      [null, 8],
      [1, 10],
      [10, 16],
    ],
  },
  {
    lod: 3,
    parts: [
      [null, 12],
      [1, 13],
    ],
  },
]
const families = [{ name: 'roof', levels }]
const visible = [7, 9, 15, 25]

test('连续点选默认增减，搜索的首条预览不会意外加入组合', () => {
  const s = createSelection(families)
  s.preview(25)
  assert.equal(s.checked, 0)
  s.choose(9, visible)
  s.choose(15, visible)
  assert.deepEqual([...s.ids], [9, 15])
  s.choose(9, visible)
  assert.equal(s.current, 15)
  s.choose(15, visible)
  assert.equal(s.current, -1)
  assert.equal(s.checked, 0)
  s.preview(7)
  s.choose(7, visible)
  assert.equal(s.checked, 1)
})

test('Shift 连选以过滤后的可见行定位，反向缩短范围，支持跨筛选追加', () => {
  const s = createSelection()
  s.choose(15, visible)
  s.choose(7, visible, { shiftKey: true })
  assert.deepEqual([...s.ids], [7, 9, 15])
  s.choose(9, visible, { shiftKey: true })
  assert.deepEqual([...s.ids], [9, 15])
  s.choose(34, [31, 34], { shiftKey: true })
  assert.deepEqual([...s.ids], [9, 15, 34])
  s.choose(31, [31, 34], { shiftKey: true, metaKey: true })
  assert.deepEqual([...s.ids], [9, 15, 34, 31])
})

test('整组切换精度保留当前分件，可适配目标精度减少的分件', () => {
  const s = createSelection(families, [15])
  s.group()
  assert.deepEqual([...s.ids], [7, 9, 15])
  assert.equal(s.current, 15)
  s.switchLevel(levels[1])
  assert.equal(s.current, 16)
  assert.deepEqual([...s.ids], [8, 10, 16])
  s.switchLevel(levels[2])
  assert.equal(s.current, 12)
  assert.deepEqual([...s.ids], [12, 13])
  s.switchLevel(levels[0])
  assert.equal(s.describe().whole, true)
})

test('手选子集按分件编号对应，缺件、跨组和跨级不能静默丢件', () => {
  const s = createSelection(families, [7, 15])
  s.focus(15)
  assert.equal(s.atLevel(levels[2]), null)
  s.switchLevel(levels[1])
  assert.equal(s.current, 16)
  assert.deepEqual([...s.ids], [8, 16])
  s.choose(9, visible)
  assert.equal(s.atLevel(levels[0]), null)
  s.choose(25, visible)
  assert.equal(s.atLevel(levels[0]), null)
})

function source(calls) {
  return async (cmd, { id, small }) => {
    calls.push([cmd, id, small])
    if (cmd === 'inspect_mesh')
      return {
        source: { file: 'scene.brf' },
        mesh: {
          name: 'wall.' + id,
          material: 'stone' + id,
          bounds: { min: [id, -2, 0], max: [id + 1, 0, 0] },
        },
        materials: [
          { flags: id === 2 ? 8 : 0, maps: [{ name: 'shared', slot: 'diffuse', origin: 'mod' }] },
        ],
      }
    if (cmd === 'geometry')
      return {
        positions: [id, -2, 0, id + 1, -2, 0, id, 0, 0],
        normals: [0, 0, 1, 0, 0, 1, 0, 0, 1],
        uv: [0, 0, 1, 0, 0, 1],
        indices: [0, 1, 2],
        colors: Array(9).fill(255),
        joints: [],
        tangents: [],
      }
    if (cmd === 'texture') return [1, 0, 0, 0, 1, 0, 0, 0, 178, 182, 201, 255]
    throw new Error(cmd)
  }
}

test('原始坐标共享一个取景范围，材质互相独立、同源贴图加载一次', async () => {
  const calls = [],
    invoke = source(calls),
    assets = createAssets(invoke)
  const b = assemble([12, 2], invoke, assets, () => {})
  await b.ready
  const [a, c] = b.group.children
  assert.deepEqual(b.errors, [])
  assert.deepEqual(
    [a, c].map((m) => m.geometry.attributes.position.getX(0)),
    [12, 2],
  )
  assert.deepEqual(
    [a, c].map((m) => m.position.toArray()),
    [
      [0, 0, 0],
      [0, 0, 0],
    ],
  )
  assert.deepEqual(b.bounds, {
    min: [2, -2, 0],
    max: [13, 0, 0],
    size: [11, 2, 0],
    center: [7.5, -1, 0],
  })
  assert.notEqual(a.material, c.material)
  assert.equal(a.material.depthWrite, true)
  assert.equal(c.material.depthWrite, false)
  assert.equal(a.material.uniforms.diffuse.value, c.material.uniforms.diffuse.value)
  assert.deepEqual(
    calls.filter(([cmd]) => cmd === 'texture'),
    [['texture', 12, false]],
  )
  b.material('wire')
  assert.ok(b.group.children.every((m) => m.material.wireframe))
  b.dispose()
  assert.equal(b.group.children.length, 0)
  assets.clear()
})

test('单一错误分件报告名称，剩余模型仍可见', async () => {
  const read = source([])
  const invoke = async (cmd, args) => {
    if (cmd === 'geometry' && args.id === 4) throw new Error('空网格')
    return read(cmd, args)
  }
  const b = assemble([4, 2], invoke, createAssets(invoke), () => {})
  await b.ready
  assert.deepEqual(b.errors, ['wall.4 · 空网格'])
  assert.deepEqual(
    b.group.children.map((m) => m.userData.part.mesh),
    [2],
  )
  assert.deepEqual(b.bounds.min, [2, -2, 0])
  assert.equal(unionBounds([]), undefined)
  b.dispose()
})

test('快速切换后旧结果不装入场景，待加载的分件停止排队', async () => {
  const calls = [],
    invoke = source(calls),
    assets = createAssets(invoke)
  const b = assemble([1, 2, 3, 4, 5, 6], invoke, assets, () => {})
  b.dispose()
  await b.ready
  assert.deepEqual(
    calls.map(([cmd]) => cmd),
    Array(4).fill('inspect_mesh'),
  )
  assert.equal(b.parts.size, 0)
  assert.equal(b.group.children.length, 0)
})

test('增选只读取新分件，保留原材质选择与预期的挂载顺序', async () => {
  const calls = [],
    invoke = source(calls),
    assets = createAssets(invoke)
  const a = assemble([12], invoke, assets, () => {})
  await a.ready
  const first = a.parts.get(12)
  const variant = { flags: 8, maps: [] }
  await first.apply(variant)
  const b = assemble([2, 12], invoke, assets, () => {}, a)
  a.dispose()
  await b.ready
  assert.equal(b.parts.get(12), first)
  assert.equal(first.definition, variant)
  assert.deepEqual(
    b.group.children.map((node) => node.userData.part.mesh),
    [2, 12],
  )
  assert.deepEqual(
    calls.filter(([cmd]) => cmd === 'inspect_mesh').map(([, id]) => id),
    [12, 2],
  )
  b.dispose()
  assets.clear()
})
