/*
 * [INPUT]: Three.js、网格和像素
 * [OUTPUT]: createViewport 与相机控制
 * [POS]: 三维显示层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import * as T from 'three'
import { OrbitControls } from 'three/addons/controls/OrbitControls.js'

// 仅在相机、资源或尺寸变化时重绘。
export function createViewport(host) {
  const renderer = new T.WebGLRenderer({ antialias: true, alpha: true })
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2))
  host.append(renderer.domElement)
  const scene = new T.Scene()
  const camera = new T.PerspectiveCamera(36, 1, 0.01, 200)
  const controls = new OrbitControls(camera, renderer.domElement)
  controls.minDistance = 0.15
  controls.maxDistance = 40
  const grid = new T.GridHelper(12, 48, 0xacc3db, 0x8596b0)
  grid.material.opacity = 0.21
  grid.material.transparent = true
  scene.add(grid, new T.HemisphereLight(0xfff8ec, 0xc6e0ff, 1.65))
  for (const [x, y, z, intensity] of [[3, 5, 4, 2.1], [-4, 1, -3, 1.3]]) {
    const lamp = new T.DirectionalLight(0xfff6e6, intensity)
    lamp.position.set(x, y, z)
    scene.add(lamp)
  }
  const mat = new T.MeshStandardMaterial({ side: T.DoubleSide, roughness: 0.82 })
  const mesh = new T.Mesh(new T.BufferGeometry(), mat)
  scene.add(mesh)
  let mode = 'map', texture, frame
  function draw() {
    if (frame) return
    frame = requestAnimationFrame(() => { frame = 0; renderer.render(scene, camera) })
  }
  controls.addEventListener('change', draw)
  new ResizeObserver(() => {
    const w = host.clientWidth, h = host.clientHeight
    if (!w || !h) return
    camera.aspect = w / h
    camera.updateProjectionMatrix()
    renderer.setSize(w, h, false)
    draw()
  }).observe(host)
  function reset() {
    controls.target.set(0, 0, 0)
    camera.position.set(0.72, 0.53, 3.92).multiplyScalar(1 / Math.min(1, camera.aspect))
    controls.update()
    draw()
  }
  function material(next = mode) {
    mode = next
    mat.wireframe = mode === 'wire'
    mat.map = mode === 'map' ? texture ?? null : null
    mat.color.set(mat.wireframe ? 0xffc381 : mat.map ? 0xffffff : 0xc1ccd5)
    mat.needsUpdate = true
    draw()
  }
  function paint(pixels, width, height) {
    texture?.dispose()
    texture = pixels ? new T.DataTexture(pixels, width, height) : null
    if (texture) {
      texture.wrapS = texture.wrapT = T.RepeatWrapping
      texture.flipY = true
      texture.colorSpace = T.SRGBColorSpace
      texture.generateMipmaps = true
      texture.minFilter = T.LinearMipmapLinearFilter
      texture.magFilter = T.LinearFilter
      texture.needsUpdate = true
    }
    material()
  }
  function clear() {
    mesh.visible = false
    mesh.geometry.dispose()
    paint()
  }
  function show(data) {
    clear()
    if (!data.indices.length) throw new Error('此网格没有可绘制的三角面')
    const geo = new T.BufferGeometry()
    geo.setAttribute('position', new T.Float32BufferAttribute(data.positions, 3))
    geo.setAttribute('normal', new T.Float32BufferAttribute(data.normals, 3))
    geo.setAttribute('uv', new T.Float32BufferAttribute(data.uv, 2))
    geo.setIndex(data.indices)
    geo.rotateX(-Math.PI / 2)
    // 长轴沿景深的网格转到侧面，避免长柄和枪管被透视压缩。
    geo.computeBoundingBox()
    const extent = geo.boundingBox.getSize(new T.Vector3())
    if (extent.z > 2 * Math.max(extent.x, extent.y)) geo.rotateY(Math.PI / 2)
    geo.center()
    const size = geo.boundingBox.getSize(new T.Vector3())
    const scale = 2.06 / Math.max(size.x, size.y, size.z, 0.0001)
    geo.scale(scale, scale, scale)
    mesh.geometry = geo
    mesh.visible = true
    mesh.rotation.set(0, 0, 0)
    grid.position.y = -size.y * scale / 2 - 0.025
    reset()
  }
  function turn() {
    mesh.rotation.x += Math.PI / 2
    grid.position.y = new T.Box3().setFromObject(mesh).min.y - 0.025
    draw()
  }
  return { show, paint, clear, material, reset, turn, toggleGrid() { grid.visible = !grid.visible; draw() } }
}
