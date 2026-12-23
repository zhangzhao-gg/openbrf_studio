/*
 * [INPUT]: 合成网格、动作时间与纹理像素
 * [OUTPUT]: 姿态插值、取景、拾取和通道的回归断言
 * [POS]: 独立于 WebView 与游戏资源的场景测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import test from 'node:test'
import assert from 'node:assert/strict'
import * as T from 'three'
import { sample, createRig } from '../ui/scene/rig.js'
import { framing, positions } from '../ui/scene/framing.js'
import { pickPart } from '../ui/scene/picking.js'
import { plane } from '../ui/resources/pixels.js'
import { horseAction, supports } from '../ui/workbench/player.js'

test('动作选择排除空轨、零时长和不匹配骨架', () => {
  const library = { animations: [{ bones: 1 }, { bones: 2 }] },
    rig = { bones: [{}] }
  assert.equal(supports(library, rig, { clip: 0, seconds: 0.1 }), true)
  assert.equal(supports(library, rig, { clip: 1, seconds: 0.1 }), false)
  assert.equal(supports(library, rig, { clip: 0, seconds: 0 }), false)
  assert.equal(supports(library, rig, { clip: null, seconds: 1 }), false)
})
test('骑乘与非骑乘姿势选择正确的坐骑动作', () => {
  assert.equal(horseAction('ride_3'), 'horse_pace_3')
  assert.equal(horseAction('ride_0'), 'horse_stand')
  assert.equal(horseAction('ready_musket'), 'horse_stand')
  assert.equal(horseAction('bind'), 'bind')
})

function triangle(palette) {
  const geo = new T.BufferGeometry()
  geo.setAttribute('position', new T.Float32BufferAttribute([-1, -1, 0, 1, -1, 0, 0, 1, 0], 3))
  geo.setIndex([0, 1, 2])
  const mat = new T.ShaderMaterial()
  if (palette) {
    geo.setAttribute('joints', new T.Uint16BufferAttribute(new Uint16Array(12), 4))
    geo.setAttribute('weights', new T.Float32BufferAttribute([1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0], 4))
    mat.uniforms.pose = { value: palette }
  }
  const mesh = new T.Mesh(geo, mat)
  mesh.userData.part = { mesh: 1, slot: 'body' }
  return mesh
}

test('非等间隔平移动作插值和边界', () => {
  const track = [
    [1, [0, 0, 0]],
    [2, [10, 0, 0]],
    [8, [16, 0, 0]],
  ]
  const read = (t) => sample(track, t, new T.Vector3(), new T.Vector3()).x
  assert.deepEqual([-5, 1, 1.5, 2, 5, 10].map(read), [0, 0, 5, 10, 13, 16])
})
test('相反符号的同一四元数保持方向', () => {
  const q = sample(
    [
      [0, [0, 0, 0, 1]],
      [1, [0, 0, 0, -1]],
    ],
    0.5,
    new T.Quaternion(),
    new T.Quaternion(),
  )
  assert.equal(q.angleTo(new T.Quaternion()), 0)
})
test('骨骼挂点和蒙皮使用同一位移', () => {
  const rig = createRig({
    bones: [{ name: 'root', position: [1, 0, 0], parent: -1, axes: [1, 0, 0, 0, 1, 0, 0, 0, 1] }],
  })
  rig.pose({ translation: [[0, [4, 0, 0]]], rotations: [[]] })
  const mesh = triangle(rig.palette)
  const xyz = []
  positions(mesh, (v) => xyz.push(v.toArray()))
  assert.deepEqual(xyz, [
    [3, -1, 0],
    [5, -1, 0],
    [4, 1, 0],
  ])
  assert.equal(rig.anchor('root').elements[12], 5)
  assert.throws(() => rig.pose({ rotations: [] }), /骨架/)
})
test('不同视角和长宽比下，取景范围包含两个角色的可见顶点', () => {
  const a = triangle(),
    b = triangle([new T.Matrix4().makeTranslation(1, 2, 1)])
  b.rotation.z = 0.5
  b.scale.set(1, 3.2, 1)
  for (const angle of [0, Math.PI / 2, -2.7]) {
    for (const ratio of [0.29, 0.8, 1.6, 3]) {
      const camera = new T.PerspectiveCamera(48, ratio, 0.01, 200)
      camera.rotation.y = angle
      const box = framing(camera, [a, b], 0.8)
      camera.position.copy(box.eye)
      camera.updateMatrixWorld()
      for (const mesh of [a, b])
        positions(mesh, (v) => {
          v.project(camera)
          assert.ok(Math.abs(v.x) <= 0.80001 && Math.abs(v.y) <= 0.80001 && Math.abs(v.z) <= 1)
        })
    }
  }
})
test('只选择可见且最靠近镜头的部件', () => {
  const far = triangle(),
    near = triangle(),
    group = new T.Group()
  near.position.z = 1
  near.userData.part = { mesh: 2, slot: 'head' }
  group.add(far, near)
  const camera = new T.PerspectiveCamera(48, 1, 0.01, 100)
  camera.position.z = 4
  const pos = new T.Vector2(0, 0)
  assert.equal(pickPart(group, camera, pos).mesh, 2)
  near.visible = false
  assert.equal(pickPart(group, camera, pos).mesh, 1)
  assert.equal(pickPart(group, camera, new T.Vector2(0.98, 0.95)), null)
})
test('单通道查看不能修改原纹理', () => {
  const rgba = new Uint8Array([10, 20, 30, 50])
  assert.deepEqual([...plane(rgba, 'a')], [50, 50, 50, 255])
  assert.deepEqual([...plane(rgba, 'rgb')], [10, 20, 30, 255])
  assert.deepEqual([...rgba], [10, 20, 30, 50])
})
