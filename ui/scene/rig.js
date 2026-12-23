/*
 * [INPUT]: BRF 骨架、位置帧和四元数轨道
 * [OUTPUT]: createRig、sample 和动作变换矩阵
 * [POS]: 角色预览的蒙皮与刚性挂点计算
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import * as T from 'three'

// 相邻关键帧不一定等间隔，动作段也可能倒序。
export function sample(track, time, value, next) {
  if (!track?.length) return value
  let lo = 0,
    hi = track.length
  while (lo < hi) {
    const mid = (lo + hi) >>> 1
    if (track[mid][0] <= time) lo = mid + 1
    else hi = mid
  }
  const [start, first] = track[Math.max(0, lo - 1)]
  value.fromArray(first)
  if (value.isQuaternion) value.normalize()
  if (!lo || lo === track.length) return value
  const [end, second] = track[lo]
  const fraction = (time - start) / (end - start)
  next.fromArray(second)
  return value.isQuaternion ? value.slerp(next.normalize(), fraction) : value.lerp(next, fraction)
}

function localMatrix({ axes, position }) {
  const columns = [0, 3, 6].map((offset) => new T.Vector3().fromArray(axes, offset))
  return new T.Matrix4().makeBasis(...columns).setPosition(...position)
}

function hierarchy(bones) {
  const order = []
  const seen = new Set()
  function add(i) {
    if (i < 0 || seen.has(i)) return
    seen.add(i)
    add(bones[i].parent)
    order.push(i)
  }
  bones.forEach((_, i) => add(i))
  return order
}

export function createRig({ bones }) {
  if (!bones.length || bones.length > 64) throw new Error('预览支持 1 到 64 根骨骼')
  const order = hierarchy(bones)
  const rest = bones.map(localMatrix)
  const world = rest.map((m) => m.clone())
  const palette = rest.map(() => new T.Matrix4())
  const names = new Map(bones.map((b, i) => [b.name.toLowerCase(), i]))
  const translation = new T.Vector3(),
    helper = new T.Vector3()
  const rotation = new T.Quaternion(),
    other = new T.Quaternion()
  const root = new T.Matrix4()
  function update(clip, time) {
    translation.set(0, 0, 0)
    if (clip) sample(clip.translation, time, translation, helper)
    root.makeTranslation(translation.x, translation.y, translation.z)
    for (const i of order) {
      const bone = bones[i],
        local = world[i],
        track = clip?.rotations[i]
      if (track?.length) {
        sample(track, time, rotation, other)
        local.makeRotationFromQuaternion(rotation).setPosition(...bone.position)
      } else local.copy(rest[i])
      local.premultiply(bone.parent < 0 ? root : world[bone.parent])
    }
  }
  update(null, 0)
  const inverse = world.map((m) => m.clone().invert())
  function pose(clip, time = 0) {
    if (clip && clip.rotations.length !== bones.length) throw new Error('动作与当前骨架不匹配')
    update(clip, time)
    for (const i of order) palette[i].multiplyMatrices(world[i], inverse[i])
  }
  return { palette, pose, world, bones, anchor: (name) => world[names.get(name?.toLowerCase())] }
}
