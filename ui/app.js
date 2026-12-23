/*
 * [INPUT]: Tauri 命令、页面控件与视口
 * [OUTPUT]: 列表、模型属性和贴图交互
 * [POS]: 前端状态管理
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import { createViewport } from './viewport.js'

const icons = {
  cube:'M12 2 3 7v10l9 5 9-5V7L12 2Zm0 10L3 7m9 5 9-5m-9 5v10M7.5 4.5l9 5',
  search:'M18 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0Zm-2 5 5 6',
  folder:'M2 6h8l2 3h10v11H2ZM2 6V4h8l2 2h8v3',
  game:'M3 4h18v13H3Zm9 13v4m-5 0h10',
  grid:'M3 3h18v18H3Zm0 6h18M3 15h18M9 3v18m6-18v18',
  reload:'M20 4v6h-6m6 0a8 8 0 1 0 0 5',
  frame:'M3 9V3h6m6 0h6v6m0 6v6h-6m-6 0H3v-6',

}
const icon = k => '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linejoin="round" stroke-linecap="round"><path d="'+icons[k]+'"/></svg>'
const $ = id => document.getElementById(id)
const invoke = (command, args) => window.__TAURI__.core.invoke(command,args)
document.querySelectorAll('[data-i]').forEach(i => i.innerHTML = icon(i.dataset.i))
const channels = {diffuse:'底色 A', diffuse2:'底色 B', normal:'法线', environment:'环境', specular:'高光'}
let view, scope = 'mod', result, selected = -1, filtered = [], active, revision = 0
function info(message) { $('status').textContent = $('status').title = message }
function dialog(title, content) {
  $('title').textContent = title
  $('detail').replaceChildren(content)
  $('modal').showModal()
}
$('close').onclick = () => $('modal').close()
$('missing').onclick = () => dialog('未找到的资源包',result.summary.missing.join('\n'))

async function openProject(mode) {
  const actions = document.querySelectorAll('[data-open]')
  actions.forEach(b => b.disabled = true)
  const previous = $('status').textContent
  info('正在读取资源…')
  try {
    const data = await invoke('load_project',{mode})
    if (!data) return info(previous)
    result = data
    const s = data.summary
    for (const id of ['workspace','reload','game']) $(id).hidden = false
    $('welcome').hidden = true
    $('module').textContent = s.module
    $('missing').hidden = !s.missing.length
    $('missing').textContent = s.missing.length+' 个缺包'
    info([s.archives.length+' BRF',s.mesh_count.toLocaleString()+' 网格',s.material_count.toLocaleString()+' 材质',s.game_found?'已关联本体':'未关联本体，请选本体目录'].join('　·　'))
    try {view ??= createViewport($('viewport'))} catch { $('notice').textContent='WebGL 2 不可用，只显示资源属性' }
    selected = -1
    $('search').value=''
    setScope(s.archives.some(a=>a.origin==='mod')?'mod':'all')
  } catch (e) {
    info(previous)
    dialog('读取失败',String(e))
  } finally {actions.forEach(b => b.disabled = false)}
}
for (const b of document.querySelectorAll('[data-open]')) b.onclick = () => openProject(b.dataset.open)

function setScope(next) {
  scope = next
  for (const btn of $('scope').children) btn.classList.toggle('active',btn.dataset.scope===scope)
  $('archive').replaceChildren(new Option('所有资源包',''))
  result.summary.archives.forEach((a,i)=>{
    if(scope==='all'||scope===a.origin) $('archive').add(new Option(a.file,String(i)))
  })
  filter()
}
function filter(){
  const q = $('search').value.trim().toLowerCase(), pack = $('archive').value
  filtered=[]
  result.meshes.forEach((m,i)=>{
    const a=result.summary.archives[m.source]
    if(scope!=='all' && scope!==a.origin) return
    if(pack!=='' && m.source!==Number(pack)) return
    if(!$('lod').checked && /\.lod\d/i.test(m.name)) return
    if(q && ![m.name,m.material,a.file].some(x=>x.toLowerCase().includes(q))) return
    filtered.push(i)
  })
  $('count').textContent=filtered.length.toLocaleString()
  $('spacer').style.height=filtered.length*35+'px'
  $('list').scrollTop=0
  select(filtered[0] ?? -1)
}
// --- 虚拟列表只创建视窗内的网格行 ---
function drawList(){
  const box=$('list'), top=Math.max(0,Math.floor(box.scrollTop/35)-2)
  const rows=filtered.slice(top,top+Math.ceil(box.clientHeight/35)+5)
  $('spacer').replaceChildren(...rows.map((id,i)=>{
    const m=result.meshes[id],b=document.createElement('button')
    b.className='row'+(id===selected?' active':'')
    b.style.top=(top+i)*35+'px'
    b.innerHTML='<i>'+icon('cube')+'</i><span></span>'
    b.lastChild.textContent=m.name
    b.title=m.name+' / '+result.summary.archives[m.source].file
    b.onclick=()=>{select(id);box.focus()}
    return b
  }))
}
$('list').onscroll=drawList
new ResizeObserver(drawList).observe($('list'))
$('list').onkeydown=e=>{
  if(!['ArrowUp','ArrowDown'].includes(e.key))return
  e.preventDefault()
  const i=filtered.indexOf(selected)+(e.key==='ArrowDown'?1:-1)
  if(filtered[i]===undefined)return
  const box=$('list')
  box.scrollTop=Math.max((i+1)*35-box.clientHeight,Math.min(i*35,box.scrollTop))
  select(filtered[i])
}
$('archive').onchange=$('lod').onchange=filter
$('search').oninput=filter
for(const b of $('scope').children) b.onclick=()=>setScope(b.dataset.scope)
for(const b of $('modes').children) b.onclick=()=>{
  for(const n of $('modes').children) n.classList.toggle('active',n===b)
  view?.material(b.dataset.view)
}
$('grid').onclick=()=>{$('grid').classList.toggle('active');view?.toggleGrid()}
$('orientation').onchange=e=>view?.orientation(e.target.value)
$('axes').onclick=()=>{$('axes').classList.toggle('active');view?.toggleOrigin()}
$('reset').onclick=()=>view?.reset()
window.onkeydown=e=>{
  if(e.target.tagName!=='INPUT' && e.key==='f' && !e.metaKey && !e.ctrlKey)view?.reset()
}

function showBounds(box) {
  $('bounds').hidden=!box
  if(!box)return
  const table=$('sizes')
  table.replaceChildren()
  for(const [label,...values] of [['','X','Y','Z'],['尺寸',...box.size],['中心',...box.center],['最小',...box.min],['最大',...box.max]]){
    const row=table.insertRow()
    for(const v of [label,...values]){
      const cell=row.insertCell()
      cell.textContent=typeof v==='number'?v.toFixed(4):v
      cell.title=String(v)
    }
  }
}
async function select(id){
  selected=id
  const gen=++revision
  drawList()
  view?.clear()
  $('props').lastElementChild.hidden=true
  $('origin').textContent=$('name').textContent=$('file').textContent=''
  if(view)$('notice').textContent=id<0?'没有匹配的网格':''
  if(id<0)return
  try {
    const trace=await invoke('inspect_mesh',{id})
    if(gen!==revision)return
    active=trace
    const {mesh,source,materials}=trace
    $('name').textContent=mesh.name
    $('file').textContent=source.file+(source.line?' · module.ini L'+source.line:' · 核心')
    $('origin').textContent=source.origin==='base'?'本体':'模组'
    $('stats').replaceChildren(...['顶点','三角面','骨骼组','形变帧'].map((label,i)=>{
      const d=document.createElement('div'),b=document.createElement('b')
      b.textContent=[mesh.vertices,mesh.triangles,mesh.bones,mesh.morphs][i].toLocaleString()
      d.append(label,b);return d
    }))
    showBounds(mesh.bounds)
    $('material').textContent=mesh.material
    $('candidate').replaceChildren(...materials.map((m,i)=>new Option((i+1)+' · '+m.source.file,i)))
    $('candidate').disabled=materials.length<2
    $('conflict').textContent=materials.length>1?'有多份同名定义，可切换预览。':materials.length?'':'未找到材质定义'
    if(view) {
      try {
        const data = await invoke('geometry',{id})
        if(gen===revision) view.show(data,mesh.bounds)
      } catch(e){ if(gen===revision) $('notice').textContent=String(e) }
    }
    if(gen!==revision)return
    $('props').lastElementChild.hidden=false
    showMaterial()
  } catch(e){if(gen===revision)$('notice').textContent=String(e)}
}
function showMaterial(){
  const mat=active.materials[$('candidate').selectedIndex]
  const gen=++revision
  view?.configure(mat)
  $('maps').replaceChildren()
  $('shader').textContent=mat?.shader||'—'
  $('mapCount').textContent=mat?.maps.length||'0'
  for(const tex of mat?.maps||[]) thumbnail(tex,gen)
}
$('candidate').onchange=showMaterial
async function thumbnail(tex,gen){
  const row=document.createElement('button')
  row.className='map'
  row.innerHTML='<canvas class="thumb"></canvas><div><span></span><div></div><span></span></div>'
  const [c,d]=row.children
  d.firstChild.textContent=channels[tex.slot]
  d.children[1].textContent=tex.file||tex.name
  $('maps').append(row)
  try {
    const raw=await invoke('texture',{id:selected,name:tex.name})
    const bytes=raw instanceof ArrayBuffer ? raw : Uint8Array.from(raw).buffer
    if(gen!==revision)return
    const h=new DataView(bytes),w=h.getUint32(0,true),y=h.getUint32(4,true)
    const pixels=new Uint8Array(bytes,8)
    view?.paint(tex.slot,pixels,w,y)
    const canvas=document.createElement('canvas')
    canvas.width=w;canvas.height=y
    canvas.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(bytes,8),w,y),0,0)
    c.width=100;c.height=100
    const ratio=100/Math.max(w,y)
    c.getContext('2d').drawImage(canvas,(100-w*ratio)/2,(100-y*ratio)/2,w*ratio,y*ratio)
    d.lastChild.textContent=w+' × '+y+' · '+(tex.origin==='mod'?'模组':'本体')
    row.onclick=()=>dialog(tex.file,canvas)
  }catch(e){d.lastChild.textContent=String(e);row.disabled=true}
}
openProject('startup')
