/*
 * [INPUT]: 角色组合、可用的骨架、动作和缓存数据
 * [OUTPUT]: createActor 组合脸部形变、人物与坐骑，标记可拾取部件
 * [POS]: 骨架求值与多部件 GPU 蒙皮之间的协调层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import * as T from 'three'
import { createRig } from './rig.js'
import { attachment } from './carry.js'
import { createSurface } from '../material.js'

const channels = new Set(['diffuse', 'normal', 'specular'])
// 原文件半张脸的中线存在亚毫米偏移。仅在预览副本焊合镜像缝。
function mirroredFace(base) {
  const geo = base.clone()
  const { position, normal } = geo.attributes
  for (let i = 0; i < position.count; i++) {
    if (Math.abs(position.getX(i)) > 0.0008) continue
    position.setX(i, 0)
    normal.setX(i, 0)
  }
  return geo
}

export function createActor(library, plan, assets, draw, options = {}) {
  const { outfit, materials, references } = plan
  const scope = assets.scope()
  const group = new T.Group()
  const human = new T.Group()
  human.scale.setScalar(outfit.scale)
  group.add(human)
  const skeleton = library.skeletons[outfit.skeleton]
  const horse = library.skeletons.find((s) => s.name.toLowerCase() === 'skel_horse')
  const rig = skeleton ? createRig(skeleton) : null
  const mount = horse && outfit.worn.horse != null ? createRig(horse) : null
  const surfaces = [],
    fixed = [],
    owned = []
  const errors = new Set(outfit.warnings)
  let mode = 'map'
  let mounted = options.mounted ?? false
  const steed = new T.Group()
  group.add(steed)
  function pose(action, horseAction, phase) {
    for (const [r, a] of [
      [rig, action],
      [mount, horseAction],
    ]) {
      if (!r) continue
      const f = a ? a.start + (a.end - a.start) * phase : 0
      r.pose(a?.data, f)
    }
    steed.visible = mounted
    for (const { obj, anchor, matrix } of fixed) {
      obj.matrix.multiplyMatrices(anchor, matrix)
      obj.matrixWorldNeedsUpdate = true
    }
    draw()
  }
  function material(next) {
    mode = next
    for (const surface of surfaces) surface.material(mode)
  }
  async function loadPart(part, i) {
    const def = materials[i],
      ref = references[i]
    const onHorse = part.slot === 'horse'
    const skeleton = onHorse ? mount : rig
    const { matrix, anchor } = attachment(part, skeleton)
    if (!anchor && (part.bone || part.carry)) throw new Error('未找到挂点 ' + (part.bone || part.carry))
    let geo = await scope.model(part.mesh, part.frame, part.blend)
    if (scope.dead) return
    if (part.mirror && part.slot === 'face') {
      geo = mirroredFace(geo)
      owned.push(geo)
    }
    const joints = geo.getAttribute('joints')
    if (joints && (!skeleton || joints.array.some((n) => n >= skeleton.bones.length)))
      throw new Error('蒙皮与骨架不匹配')
    const surface = createSurface(draw, joints ? skeleton.palette : null, part.tint)
    surfaces.push(surface)
    surface.configure(def)
    surface.material(mode)
    const container = onHorse ? steed : human
    const obj = new T.Mesh(geo, surface.mat)
    obj.userData.part = part
    obj.frustumCulled = false
    const node = new T.Group()
    if (anchor) {
      node.matrixAutoUpdate = false
      node.matrix.multiplyMatrices(anchor, matrix)
      fixed.push({ anchor, matrix, obj: node })
    }
    node.add(obj)
    if (part.mirror) {
      const other = obj.clone()
      other.scale.x = -1
      node.add(other)
    }
    container.add(node)
    draw()
    if (!def) {
      errors.add('缺少材质 ' + ref.material)
      return
    }
    await Promise.all(
      def.maps
        .filter((m) => channels.has(m.slot))
        .map(async (map) => {
          try {
            const tex = await scope.texture(part.mesh, map)
            if (!scope.dead) surface.apply(map.slot, tex)
          } catch (e) {
            errors.add(map.name + ' · ' + String(e))
          }
        }),
    )
  }
  const ready = Promise.all(
    outfit.parts.map((p, i) =>
      loadPart(p, i).catch((e) => {
        errors.add(references[i].name + ' · ' + e.message)
      }),
    ),
  )
  function dispose() {
    group.removeFromParent()
    for (const s of surfaces) s.dispose()
    for (const geo of owned) geo.dispose()
    scope.dispose()
    draw()
  }
  return {
    ready,
    pose,
    group,
    errors,
    dispose,
    material,
    rig,
    mount,
    outfit,
    get mounted() {
      return mounted
    },
    setMounted(value) {
      mounted = value
      steed.visible = value
      draw()
    },
  }
}
