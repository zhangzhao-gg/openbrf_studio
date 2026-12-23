/*
 * [INPUT]: 装备携带位、物品长度、骨骼名称
 * [OUTPUT]: attachment 返回挂点和局部变换
 * [POS]: 角色骨架与随身装备的连接
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import * as T from 'three'

// 携带位为 itcf_carry_mask 的高 7 位。旋转顺序按局部轴依次应用。
const waist = 'abdomen',
  back = 'thorax'
const placements = new Map([
  [1, [waist, [0.24, 0.1, 0.1], ['y', 88.2, 'z', -126.05, 'x', 6.88, 'y', -11.46]]],
  [2, [waist, [0.21, 0.12, 0.14], ['y', 82.8, 'z', 57.3, 'y', 191.46], 0.3]],
  [3, [waist, [0.04, 0.25, 0.15], ['y', 9, 'z', -143.24, 'y', -2.86]]],
  [4, [waist, [-0.04, 0.25, 0.15], ['y', -189, 'z', -143.24, 'y', 2.86]]],
  [5, [waist, [-0.21, 0.15, 0], ['y', 82.8, 'z', -143.24, 'y', -11.46]]],
  [6, [waist, [-0.05, 0.03, -0.19], ['y', 9, 'z', 63, 'y', 180]]],
  [7, [waist, [-0.23, 0.05, 0], ['y', 82.8, 'z', 28.65, 'y', -2.86, 'x', 11.46]]],
  [8, [back, [-0.05, 0.02, -0.17], ['z', 21.6]]],
  [9, ['thigh.R', [-0.1, 0, 0.05], ['y', -90, 'z', 54, 'y', -5.73]]],
  [10, [waist, [-0.07, 0.25, 0.15], ['y', 9, 'z', -85.94, 'y', -2.86]]],
  [11, [waist, [0.25, 0.03, -0.1], ['y', -252, 'x', -14.32, 'z', -48.6]]],
  [12, [waist, [0.21, 0.12, 0.14], ['y', 82.8, 'z', 57.3, 'y', 191.46], 0.1]],
  [16, [back, [-0.19, 0.29, -0.17], ['z', 32.4, 'y', 180], 0.3]],
  [17, [back, [-0.19, 0.29, -0.17], ['z', -147.6]]],
  [18, [back, [-0.19, 0.04, -0.18], ['y', 189, 'z', 63]]],
  [19, [back, [-0.22, -0.06, -0.2], ['y', -179.82, 'z', 63]]],
  [20, [waist, [0.18, -0.1, -0.1], ['y', 126]]],
  [21, [back, [0.19, 0.34, -0.155], ['z', -32.4, 'y', 81, 'z', 5.73], -0.5]],
  [22, [back, [-0.05, 0, -0.19], ['z', -32.4, 'y', -90]]],
  [23, [back, [-0.19, 0.29, -0.17], ['z', 32.4], null, -0.67]],
  [24, [back, [-0.06, 0.18, -0.2], ['y', -189, 'z', 90]]],
  [33, [waist, [0.23, 0.15, 0.23], ['y', -82.8, 'z', 85.94, 'y', -11.46]]],
  [34, [waist, [0.05, 0.19, 0.24], ['y', -126, 'z', 103.13, 'y', -11.46]]],
])
const axes = { x: new T.Vector3(1, 0, 0), y: new T.Vector3(0, 1, 0), z: new T.Vector3(0, 0, 1) }
export function attachment(part, rig) {
  const matrix = new T.Matrix4()
  if (!part.carry) return { anchor: rig?.anchor(part.bone), matrix }
  const spec = placements.get(part.carry)
  if (!spec) throw new Error('未知携带位置 ' + part.carry)
  const [name, point, rotations, offset, distance = 0] = spec
  matrix.makeTranslation(...point)
  for (let i = 0; i < rotations.length; i += 2) {
    const angle = T.MathUtils.degToRad(rotations[i + 1])
    matrix.multiply(new T.Matrix4().makeRotationAxis(axes[rotations[i]], angle))
  }
  matrix.multiply(
    new T.Matrix4().makeTranslation(0, offset == null ? distance : offset - part.length, 0),
  )
  return { anchor: rig?.anchor(name), matrix }
}
