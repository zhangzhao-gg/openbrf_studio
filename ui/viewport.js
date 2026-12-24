/*
 * [INPUT]: Three.js、装配好的静态网格组和角色
 * [OUTPUT]: 共用视口、物品斜视取景、组合取景、整体视角与单件临时坐标变换
 * [POS]: 统一绘制网格、单人及双人分区视图，连接部件拾取
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import * as T from 'three'
import { OrbitControls } from 'three/addons/controls/OrbitControls.js'
import { bindPicking } from './scene/picking.js'
import { framing, renderViews } from './scene/framing.js'

// BRF 文件坐标到视图的合成变换。普通视图 (-X,Z,Y)，头盔视图 (X,Y,Z)。
function orient(mode) {
  if (mode === 'standard')
    return new T.Matrix4().set(-1, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 1)
  if (mode === 'side') return new T.Matrix4().makeRotationZ(-Math.PI / 2)
  return new T.Matrix4()
}

export function createViewport(host) {
  const renderer = new T.WebGLRenderer({ antialias: true, alpha: true })
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2))
  host.append(renderer.domElement)
  const scene = new T.Scene()
  const camera = new T.PerspectiveCamera(60, 1, 0.02, 20)
  const controls = new OrbitControls(camera, renderer.domElement)
  const grid = new T.GridHelper(20, 40, 0xb4cae0, 0x899eb8)
  grid.material.opacity = 0.23
  grid.material.transparent = true
  grid.material.depthWrite = false
  const axes = new T.AxesHelper(0.5)
  axes.visible = false
  const mesh = new T.Group()
  let assembly
  mesh.visible = false
  scene.add(grid, mesh, axes)
  let actors = [],
    shade = 'map',
    bounds,
    frame,
    mode = 'standard'
  bindPicking(
    renderer.domElement,
    camera,
    () => actors,
    () => (assembly?.parts.size > 1 ? mesh : null),
  )
  const render = () => renderViews(renderer, scene, camera, actors)
  function aspect() {
    const size = renderer.getSize(new T.Vector2())
    camera.aspect = Math.max(size.x, 1) / Math.max(size.y, 1) / Math.max(1, actors.length)
    camera.updateProjectionMatrix()
  }
  function fit(groups, fill) {
    const box = framing(camera, groups, fill)
    if (!box) return
    controls.target.copy(box.target)
    camera.position.copy(box.eye)
    controls.maxDistance = Math.max(controls.maxDistance, box.distance * 4)
    camera.far = Math.max(camera.far, box.distance * 5)
    camera.updateProjectionMatrix()
    controls.update()
    draw()
  }
  function draw() {
    if (frame) return
    frame = requestAnimationFrame(() => {
      frame = 0
      render()
    })
  }
  controls.addEventListener('change', draw)
  new ResizeObserver(() => {
    const w = host.clientWidth,
      h = host.clientHeight
    if (!w || !h) return
    renderer.setSize(w, h, false)
    aspect()
    draw()
  }).observe(host)

  // OpenBRF 先缩放模型再投影。等价地改变相机距离，保留原点与原始单位。
  function frameActors(angle = 0) {
    const mounted = actors.some((a) => a.mounted)
    const height = mounted ? 1.35 : 1.03
    const distance = Math.max(mounted ? 4.25 : 2.99, 1.35 / camera.aspect)
    camera.fov = 48
    camera.near = 0.01
    camera.far = 100
    controls.minDistance = 0.12
    controls.maxDistance = 18
    controls.target.set(0, height, 0)
    camera.position.set(distance * Math.sin(angle), height + 0.15, distance * Math.cos(angle))
    camera.updateProjectionMatrix()
    controls.update()
    fit(
      actors.map((a) => a.group),
      0.8,
    )
    draw()
  }
  function display(next, keep = false) {
    for (const a of actors) if (!next.includes(a)) a.dispose()
    actors = next
    aspect()
    actors.forEach((a) => {
      a.group.quaternion.setFromRotationMatrix(orient('standard'))
      a.material(shade)
      scene.add(a.group)
    })
    if (!keep) frameActors()
    draw()
  }
  let draft
  function applyDraft(next) {
    draft = next
    const axes = orient(mode)
    mesh.position.set(0, 0, 0)
    mesh.scale.setScalar(next?.scale ?? 1)
    mesh.quaternion.setFromRotationMatrix(axes)
    if (next) {
      const rotations = next.rotate.map((v) => T.MathUtils.degToRad(v))
      mesh.rotateOnAxis(new T.Vector3(0, 0, 1), rotations[2])
      mesh.rotateOnAxis(new T.Vector3(0, 1, 0), rotations[1])
      mesh.rotateOnAxis(new T.Vector3(1, 0, 0), rotations[0])
      mesh.position.set(...next.offset).applyMatrix4(axes)
    }
    draw()
  }
  function reset(angle = 0) {
    if (actors.length) return frameActors(angle)
    camera.fov = 60
    if (!mesh.visible) return
    const transform = orient(mode)
    mesh.quaternion.setFromRotationMatrix(transform)
    axes.quaternion.copy(mesh.quaternion)
    if (draft) applyDraft(draft)
    const center = new T.Vector3(...bounds.center).applyMatrix4(transform)
    const diagonal = Math.hypot(...bounds.size) || 1
    const scale = axes.visible ? Math.max(2 * center.length() + diagonal, 1) : diagonal
    controls.target.copy(axes.visible ? new T.Vector3() : center)
    controls.minDistance = 0.1 * scale
    controls.maxDistance = 3.6 * scale
    camera.position.copy(controls.target)
    camera.position.z += (mode === 'side' ? 1.03 / Math.min(1, camera.aspect) : 0.78) * scale
    if (assembly.oblique && mode === 'standard' && !axes.visible) {
      camera.position.addScaledVector(new T.Vector3(0.32, 1, 0), scale)
    }
    camera.near = 0.02 * scale
    camera.far = 20 * scale
    camera.updateProjectionMatrix()
    controls.update()
    if (!axes.visible && (assembly.parts.size > 1 || assembly.item)) fit([mesh], 0.82)
    draw()
  }
  function clear() {
    for (const a of actors) a.dispose()
    actors = []
    aspect()
    mesh.visible = false
    applyDraft()
    assembly?.dispose()
    assembly = null
    draw()
  }
  function show(bundle, keepCamera = false) {
    if (!bundle.group.children.length || !bundle.bounds) throw new Error('没有可绘制的三角面')
    assembly = bundle
    mesh.add(assembly.group)
    assembly.material(shade)
    bounds = assembly.bounds
    mesh.visible = true
    if (keepCamera) applyDraft()
    else reset()
  }
  return {
    show,
    clear,
    reset,
    draw,
    display,
    frameActors,
    applyDraft,
    material(next) {
      shade = next
      assembly?.material(next)
      for (const a of actors) a.material(next)
    },
    exportImage({ width, height, angle, transparent }) {
      renderer.setPixelRatio(1)
      renderer.setSize(width, height, false)
      renderer.setClearColor(transparent ? 0x000000 : 0x29323e, transparent ? 0 : 1)
      aspect()
      grid.visible = false
      if (actors.length) frameActors((angle * Math.PI) / 180)
      else {
        reset()
        camera.position
          .sub(controls.target)
          .applyAxisAngle(new T.Vector3(0, 1, 0), (angle * Math.PI) / 180)
          .add(controls.target)
        controls.update()
        fit([mesh], 0.86)
      }
      render()
      return renderer.domElement.toDataURL('image/png')
    },
    capture() {
      if (!mesh.visible && !actors.length) return null
      renderer.setClearColor(0x29323e, 1)
      render()
      const image = renderer.domElement.toDataURL('image/png')
      renderer.setClearColor(0, 0)
      draw()
      return image
    },
    orientation(next) {
      mode = next
      reset()
    },
    toggleOrigin() {
      axes.visible = !axes.visible
      reset()
    },
    toggleGrid() {
      grid.visible = !grid.visible
      draw()
    },
  }
}
