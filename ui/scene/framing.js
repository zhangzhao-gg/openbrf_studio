/*
 * [INPUT]: 当前骨骼调色板、已装配网格与相机方向
 * [OUTPUT]: 可见顶点的世界坐标与透视取景范围
 * [POS]: 为对比视口、PNG 和部件选择共用同一姿态
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import * as T from 'three'

// 与顶点着色器使用同一组矩阵。在取景和点击时求值，不进入每帧循环。
export function positions(mesh, emit) {
  const { position, joints, weights } = mesh.geometry.attributes
  const palette = mesh.material.uniforms?.pose?.value
  const point = new T.Vector3(),
    rest = new T.Vector3(),
    part = new T.Vector3()
  for (let i = 0; i < position.count; i++) {
    rest.fromBufferAttribute(position, i)
    point.copy(rest)
    if (palette && weights) {
      let total = 0
      point.set(0, 0, 0)
      for (let j = 0; j < 4; j++) {
        const w = weights.array[4 * i + j]
        if (!w) continue
        total += w
        const matrix = palette[joints.array[4 * i + j]]
        point.addScaledVector(part.copy(rest).applyMatrix4(matrix), w)
      }
      if (!total) point.copy(rest)
    }
    emit(point.applyMatrix4(mesh.matrixWorld), i)
  }
}

export function framing(camera, groups, fill = 0.86) {
  const invert = camera.quaternion.clone().invert()
  const y = Math.tan(T.MathUtils.degToRad(camera.fov / 2)) * fill
  const x = y * camera.aspect
  let left = Infinity,
    right = -Infinity,
    bottom = Infinity,
    top = -Infinity,
    front = -Infinity,
    back = Infinity
  // 分别计算能容下所有顶点的四个视锥侧面，保留透视深度。
  function include(p) {
    p.applyQuaternion(invert)
    left = Math.min(left, p.x - x * p.z)
    right = Math.max(right, p.x + x * p.z)
    bottom = Math.min(bottom, p.y - y * p.z)
    top = Math.max(top, p.y + y * p.z)
    front = Math.max(front, p.z)
    back = Math.min(back, p.z)
  }
  for (const group of groups) {
    group.updateMatrixWorld(true)
    group.traverseVisible((obj) => {
      if (obj.isMesh) positions(obj, include)
    })
  }
  if (!Number.isFinite(front)) return
  const center = (front + back) / 2
  const target = new T.Vector3((left + right) * 0.5, (top + bottom) * 0.5, center).applyQuaternion(
    camera.quaternion,
  )
  const z = Math.max((right - left) / (2 * x), (top - bottom) / (2 * y), front + camera.near * 2)
  const distance = z - center
  const eye = new T.Vector3(0, 0, distance).applyQuaternion(camera.quaternion).add(target)
  return { target, eye, distance }
}

export function renderViews(renderer, scene, camera, actors) {
  if (actors.length !== 2) return renderer.render(scene, camera)
  const { x: width, y: height } = renderer.getSize(new T.Vector2())
  const half = Math.floor(width / 2)
  renderer.setScissorTest(true)
  try {
    for (let i = 0; i < 2; i++) {
      actors[0].group.visible = i === 0
      actors[1].group.visible = i === 1
      const w = i ? width - half : half
      renderer.setViewport(i * half, 0, w, height)
      renderer.setScissor(i * half, 0, w, height)
      renderer.render(scene, camera)
    }
  } finally {
    for (const actor of actors) actor.group.visible = true
    renderer.setScissorTest(false)
    renderer.setViewport(0, 0, width, height)
  }
}
