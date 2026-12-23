/*
 * [INPUT]: 画布点击位置、左右视口与当前姿态的世界顶点
 * [OUTPUT]: 最靠近镜头的装备部件或静态网格
 * [POS]: 三维选择与界面资源跳转之间的边界
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import * as T from 'three'
import { positions } from './framing.js'

function intersect(node, ray) {
  const vertices = new Float32Array(node.geometry.attributes.position.count * 3)
  positions(node, (p, i) => p.toArray(vertices, 3 * i))
  const indices = node.geometry.index.array
  const a = new T.Vector3(),
    b = new T.Vector3(),
    c = new T.Vector3(),
    hit = new T.Vector3()
  let nearest = Infinity
  for (let i = 0; i < indices.length; i += 3) {
    a.fromArray(vertices, 3 * indices[i])
    b.fromArray(vertices, 3 * indices[i + 1])
    c.fromArray(vertices, 3 * indices[i + 2])
    if (ray.intersectTriangle(a, b, c, false, hit))
      nearest = Math.min(nearest, hit.distanceToSquared(ray.origin))
  }
  return nearest
}

export function pickPart(group, camera, uv) {
  camera.updateMatrixWorld()
  const caster = new T.Raycaster()
  caster.setFromCamera(uv, camera)
  let min = Infinity,
    part = null
  group.updateMatrixWorld(true)
  group.traverseVisible((obj) => {
    if (!obj.isMesh || !obj.userData.part) return
    const distance = intersect(obj, caster.ray)
    if (distance < min) {
      min = distance
      part = obj.userData.part
    }
  })
  return part
}

export function bindPicking(canvas, camera, getActors, getMeshes = () => null) {
  let start
  canvas.addEventListener('pointerdown', (e) => {
    start = e.button === 0 ? [e.clientX, e.clientY] : null
  })
  canvas.addEventListener('pointerup', (e) => {
    const group = getMeshes()
    const actors = group ? [{ group }] : getActors()
    if (!actors.length || !start || Math.hypot(e.clientX - start[0], e.clientY - start[1]) > 4) return
    start = null
    const rect = canvas.getBoundingClientRect()
    const col = ((e.clientX - rect.left) / rect.width) * actors.length
    const i = Math.floor(col)
    if (!actors[i]) return
    const uv = new T.Vector2((col - i) * 2 - 1, 1 - (2 * (e.clientY - rect.top)) / rect.height)
    const detail = pickPart(actors[i].group, camera, uv)
    canvas.dispatchEvent(
      new CustomEvent(group ? 'studio-mesh' : 'studio-part', { detail, bubbles: true }),
    )
  })
}
