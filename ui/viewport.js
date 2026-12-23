/*
 * [INPUT]: Three.js、网格和像素
 * [OUTPUT]: createViewport 与相机控制
 * [POS]: 三维显示层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import * as T from 'three'
import { OrbitControls } from 'three/addons/controls/OrbitControls.js'
import { createSurface } from './material.js'

// BRF 文件坐标到视图的合成变换。普通视图 (-X,Z,Y)，头盔视图 (X,Y,Z)。
function orient(mode) {
  if (mode==='standard') return new T.Matrix4().set(-1,0,0,0, 0,0,1,0, 0,1,0,0, 0,0,0,1)
  if (mode==='side') return new T.Matrix4().makeRotationZ(-Math.PI / 2)
  return new T.Matrix4()
}

function geometry(data){
  const geo = new T.BufferGeometry()
  geo.setAttribute('position',new T.Float32BufferAttribute(data.positions,3))
  geo.setAttribute('normal',new T.Float32BufferAttribute(data.normals,3))
  geo.setAttribute('uv',new T.Float32BufferAttribute(data.uv,2))
  geo.setAttribute('rgb',new T.Uint8BufferAttribute(data.colors,3,true))
  geo.setIndex(data.indices)
  if(data.tangents.length)geo.setAttribute('tangent',new T.Float32BufferAttribute(data.tangents,4))
  else geo.computeTangents()
  return geo
}
export function createViewport(host) {
  const renderer = new T.WebGLRenderer({ antialias: true, alpha: true })
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2))
  host.append(renderer.domElement)
  const scene = new T.Scene()
  const camera = new T.PerspectiveCamera(60, 1, 0.02, 20)
  const controls = new OrbitControls(camera, renderer.domElement)
  const grid = new T.GridHelper(20,40,0xb4cae0,0x899eb8)
  grid.material.opacity=0.23
  grid.material.transparent=true
  grid.material.depthWrite=false
  const axes=new T.AxesHelper(0.5)
  axes.visible=false
  const surface=createSurface(draw)
  const mesh=new T.Mesh(new T.BufferGeometry(),surface.mat)
  mesh.visible=false
  scene.add(grid,mesh,axes)
  let bounds,frame,mode='standard'
  function draw(){
    if(frame)return
    frame=requestAnimationFrame(()=>{frame=0;renderer.render(scene,camera)})
  }
  controls.addEventListener('change',draw)
  new ResizeObserver(()=>{
    const w=host.clientWidth,h=host.clientHeight
    if(!w||!h)return
    camera.aspect=w/h
    camera.updateProjectionMatrix()
    renderer.setSize(w,h,false)
    draw()
  }).observe(host)

  // OpenBRF 先缩放模型再投影。等价地改变相机距离，保留原点与原始单位。
  function reset(){
    if(!mesh.visible)return
    const transform=orient(mode)
    mesh.quaternion.setFromRotationMatrix(transform)
    axes.quaternion.copy(mesh.quaternion)
    const center=new T.Vector3(...bounds.center).applyMatrix4(transform)
    const diagonal=Math.hypot(...bounds.size)||1
    const scale=axes.visible ? Math.max(2*center.length()+diagonal,1) : diagonal
    controls.target.copy(axes.visible?new T.Vector3():center)
    controls.minDistance=0.1*scale
    controls.maxDistance=3.6*scale
    camera.position.copy(controls.target)
    camera.position.z+=(mode==='side'?1.03/Math.min(1,camera.aspect):0.78)*scale
    camera.near=0.02*scale
    camera.far=20*scale
    camera.updateProjectionMatrix()
    controls.update()
    draw()
  }
  function clear(){
    mesh.visible=false
    mesh.geometry.dispose()
    surface.configure()
  }
  function show(data,box){
    if(!data.indices.length || !box)throw new Error('此网格没有可绘制的三角面')
    mesh.geometry=geometry(data)
    bounds=box
    mesh.visible=true
    reset()
  }
  return {show,clear,reset,material:surface.material,configure:surface.configure,paint:surface.paint,
    orientation(next){mode=next;reset()},
    toggleOrigin(){axes.visible=!axes.visible;reset()},
    toggleGrid(){grid.visible=!grid.visible;draw()}
  }
}
