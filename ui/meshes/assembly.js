/*
 * [INPUT]: 网格编号、BRF 元数据、原始坐标、各分件材质、共享缓存和上次装配
 * [OUTPUT]: 一个同坐标的 Three.js 组、逐件状态、整体范围与释放接口
 * [POS]: 桌面网格预览和命令行出图共用的静态场景装配
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import * as T from 'three'
import { createSurface } from '../material.js'

// 先汇总 BRF 的原始位置范围，再由外层统一切换视角。分件不各自平移或归一化。
export function unionBounds(boxes) {
  const valid = boxes.filter(Boolean)
  if (valid.length < 2) return valid[0]
  const min = [Infinity, Infinity, Infinity],
    max = [-Infinity, -Infinity, -Infinity]
  for (const box of valid) {
    for (let i = 0; i < 3; i++) {
      min[i] = Math.min(min[i], box.min[i])
      max[i] = Math.max(max[i], box.max[i])
    }
  }
  const size = max.map((x, i) => x - min[i])
  const center = min.map((x, i) => x + size[i] / 2)
  return { min, max, size, center }
}

function createPart(id, assets, draw, small) {
  const model = assets.scope()
  const surface = createSurface(draw)
  let maps, trace, node, failure, definition
  const warnings = new Set()
  async function apply(def) {
    maps?.dispose()
    const scope = (maps = assets.scope())
    definition = def
    warnings.clear()
    surface.configure(def)
    if (!def) warnings.add('未找到材质 ' + trace.mesh.material)
    const channels = def?.maps.filter((m) => ['diffuse', 'normal', 'specular'].includes(m.slot)) ?? []
    await Promise.all(
      channels.map(async (map) => {
        try {
          const tex = await texture(map)
          if (!scope.dead) surface.apply(map.slot, tex)
        } catch (e) {
          if (!scope.dead) warnings.add(map.name + ' · ' + (e?.message ?? String(e)))
        }
      }),
    )
  }
  function texture(map) {
    return maps.texture(id, map, small, trace.source.file)
  }
  async function load(invoke) {
    try {
      trace = await invoke('inspect_mesh', { id })
      if (model.dead) return
      const geo = await model.model(id, 0)
      if (model.dead) return
      node = new T.Mesh(geo, surface.mat)
      node.name = trace.mesh.name
      node.userData.part = { mesh: id }
    } catch (e) {
      failure = e?.message ?? String(e)
    }
    if (!model.dead && trace) await apply(trace.materials[0])
  }
  function dispose() {
    model.dispose()
    maps?.dispose()
    surface.dispose()
  }
  return {
    id,
    load,
    apply,
    dispose,
    texture,
    material: surface.material,
    get trace() {
      return trace
    },
    get node() {
      return node
    },
    get definition() {
      return definition
    },
    get errors() {
      return failure ? [failure, ...warnings] : [...warnings]
    },
  }
}

// 从上一次已完成的装配转交仍需显示的分件，保留独立的材质选择。
function retain(previous, ids, small) {
  const kept = new Map()
  if (!previous?.group.children.length || small !== previous.small) return kept
  for (const id of ids) {
    const part = previous.parts.get(id)
    if (!part?.node) continue
    previous.parts.delete(id)
    part.node.removeFromParent()
    kept.set(id, part)
  }
  return kept
}

export function assemble(ids, invoke, assets, draw, previous) {
  const group = new T.Group()
  let dead = false
  const small = ids.length > 32
  const parts = retain(previous, ids, small)
  const pending = ids.filter((id) => !parts.has(id)).values()
  async function worker() {
    for (const id of pending) {
      if (dead) return
      const part = createPart(id, assets, draw, small)
      parts.set(id, part)
      await part.load(invoke)
    }
  }
  // 限制并发解码，按原选择顺序挂载，加载速度不改变透明面顺序。
  async function load() {
    await Promise.all(Array.from({ length: Math.min(4, ids.length) }, worker))
    if (dead) return
    for (const id of ids) {
      const node = parts.get(id).node
      if (node) group.add(node)
    }
  }
  function dispose() {
    if (dead) return
    dead = true
    group.removeFromParent()
    group.clear()
    for (const part of parts.values()) part.dispose()
    parts.clear()
  }
  return {
    group,
    parts,
    dispose,
    small,
    ready: load(),
    material(mode) {
      for (const part of parts.values()) part.material(mode)
    },
    get bounds() {
      return unionBounds([...parts.values()].filter((p) => p.node).map((p) => p.trace.mesh.bounds))
    },
    get errors() {
      return [...parts.values()].flatMap((p) =>
        p.errors.map((s) => (p.trace?.mesh.name ?? '#' + p.id) + ' · ' + s),
      )
    },
  }
}
