/*
 * [INPUT]: Tauri 资源查询返回的顶点和不同精度的 RGBA8
 * [OUTPUT]: geometry、decodePixels 与预览资源缓存
 * [POS]: WebGL 共享数据与生命周期
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import * as T from 'three'
import { makeTexture } from '../material.js'

export function geometry(data) {
  const geo = new T.BufferGeometry()
  geo.setAttribute('position', new T.Float32BufferAttribute(data.positions, 3))
  geo.setAttribute('normal', new T.Float32BufferAttribute(data.normals, 3))
  geo.setAttribute('uv', new T.Float32BufferAttribute(data.uv, 2))
  geo.setAttribute('rgb', new T.Uint8BufferAttribute(data.colors, 3, true))
  geo.setIndex(data.indices)
  if (data.joints.length) {
    geo.setAttribute('joints', new T.Uint16BufferAttribute(data.joints, 4))
    geo.setAttribute('weights', new T.Float32BufferAttribute(data.weights, 4))
  }
  if (data.tangents.length) geo.setAttribute('tangent', new T.Float32BufferAttribute(data.tangents, 4))
  else geo.computeTangents()
  return geo
}
export function decodePixels(raw) {
  const bytes = raw instanceof ArrayBuffer ? raw : Uint8Array.from(raw).buffer
  const header = new DataView(bytes)
  const width = header.getUint32(0, true),
    height = header.getUint32(4, true)
  if (8 + width * height * 4 !== bytes.byteLength) throw new Error('纹理数据不完整')
  return { pixels: new Uint8Array(bytes, 8), width, height }
}

// 同一轮换装复用纹理与模型，最后一个使用者离开后交给缓存按内存上限淘汰。
export function createAssets(invoke) {
  const pool = new Map()
  let bytes = 0,
    active = 0
  const pending = []
  function drain() {
    while (active < 4 && pending.length) {
      active++
      pending
        .shift()()
        .finally(() => {
          active--
          drain()
        })
    }
  }
  function queued(load) {
    return new Promise((resolve, reject) => {
      pending.push(() => Promise.resolve().then(load).then(resolve, reject))
      drain()
    })
  }
  function trim() {
    for (const [key, e] of pool) {
      if (bytes <= 96 * 1024 * 1024) break
      if (e.refs || !e.value) continue
      e.value.dispose()
      bytes -= e.bytes
      pool.delete(key)
    }
  }
  function scope() {
    const used = new Set()
    let dead = false
    function take(key, load) {
      if (dead) return Promise.reject(new Error('预览已更换'))
      let e = pool.get(key)
      if (!e) {
        e = { refs: 0, bytes: 0 }
        e.promise = queued(async () => {
          if (!e.refs) throw new Error('预览已更换')
          const [value, size] = await load()
          if (pool.get(key) !== e) {
            value.dispose()
            throw new Error('资源已释放')
          }
          e.value = value
          bytes += e.bytes = size
          trim()
          return value
        }).catch((err) => {
          if (pool.get(key) === e) pool.delete(key)
          throw err
        })
      }
      if (!used.has(e)) {
        used.add(e)
        e.refs++
      }
      pool.delete(key)
      pool.set(key, e)
      drain()
      return e.promise
    }
    function model(id, frame, blend) {
      return take('g:' + id + ':' + frame + ':' + JSON.stringify(blend), async () => {
        const data = await invoke('geometry', { id, frame, blend })
        if (!data.indices.length) throw new Error('空网格')
        const geo = geometry(data)
        return [
          geo,
          Object.values(geo.attributes).reduce(
            (a, b) => a + b.array.byteLength,
            geo.index.array.byteLength,
          ),
        ]
      })
    }
    function texture(id, map, small = true, source = '') {
      const key = ['t', small, source, map.origin, map.file ?? map.name].join(':')
      return take(key, async () => {
        const { pixels, width, height } = decodePixels(
          await invoke('texture', { id, name: map.name, small }),
        )
        return [makeTexture(pixels, width, height), pixels.byteLength * 2]
      })
    }
    function dispose() {
      dead = true
      for (const e of used) e.refs--
      used.clear()
      trim()
    }
    return {
      model,
      texture,
      dispose,
      get dead() {
        return dead
      },
    }
  }
  function clear() {
    for (const e of pool.values()) e.value?.dispose()
    pool.clear()
    bytes = 0
  }
  return { scope, clear }
}
