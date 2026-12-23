/*
 * [INPUT]: 资源快照、页面控件与选择回调
 * [OUTPUT]: 统一搜索、跨页定位与键盘导航
 * [POS]: 工作区左栏
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
const $=id=>document.getElementById(id)
export const slots={head:'头部',body:'身体',hands:'手部',feet:'腿部',melee:'近战',ranged:'远程',ammo:'弹药',shield:'盾牌',horse:'坐骑',other:'其他',face:'面部',hair:'发型',beard:'胡须'}
export const kinds=['未分类','坐骑','单手武器','双手武器','长杆武器','箭','弩矢','盾牌','弓','弩','投掷武器','货物','头盔','护甲','靴子','手套','手枪','火枪','弹药','动物','书籍']
const names={mesh:'资源浏览器',item:'装备列表',troop:'兵种列表'}
const tabs={mesh:{mod:'模组',base:'本体',all:'全部'},item:{all:'全部',weapon:'武器',armor:'防具'},troop:{unit:'士兵',hero:'英雄',all:'全部'}}
const prompts={mesh:'搜索网格、材质、BRF',item:'搜索装备、模型、编号',troop:'搜索兵种、阵营、编号'}
const defaultScope={mesh:'mod',item:'all',troop:'unit'}
export const normalize=s=>String(s).toLowerCase().replace(/\s+/g,'')
export function createBrowser(onSelect,icon){
  const box=$('list')
  const memory={}
  let data,roster,groups,page,scope,filtered=[],selected=-1,height=35
  function load(next,focus){
    data=next;roster=data.roster
    groups={mesh:data.meshes,item:roster.items,troop:roster.troops}
    for(const b of $('pages').children)b.disabled=!groups[b.dataset.page].length
    for(const k of Object.keys(memory))delete memory[k]
    page=null
    if(focus){
      const id=data.meshes.findIndex(m=>m.name===focus.mesh&&data.summary.archives[m.source].file===focus.file)
      if(id>=0)return go("mesh",id)
    }
    const example=roster.troops.find(t=>!(t.flags&0x30)&&t.level>0&&t.guaranteed.includes('body')&&t.inventory.some(i=>roster.items[i]?.kind===17)&&t.inventory.some(i=>roster.items[i]?.slot==='head'))
    if(example && data.skeletons.length)go('troop',example.index)
    else go('mesh')
  }
  function go(to,id){
    if(page)memory[page]={scope,q:$('search').value,pack:$('archive').value,selected}
    page=to
    const prior=memory[to]
    height=page==='mesh'?35:49
    for(const b of $('pages').children)b.classList.toggle('active',b.dataset.page===page)
    $('listTitle').textContent=names[page]
    $('search').placeholder=prompts[page]
    $('lodRow').hidden=page!=='mesh'
    $('search').value=id==null?prior?.q??'':''
    const scope0=page==='mesh'&&!data.summary.archives.some(a=>a.origin==='mod')?'all':defaultScope[page]
    const target=id==null?prior?.selected:id
    if(id!=null && page==='mesh' && /\.lod\d/i.test(groups.mesh[id]?.name))$('lod').checked=true
    const start=id==null?prior?.scope??scope0:page==='troop'?(groups.troop[id]?.flags&16?'hero':'unit'):'all'
    setScope(start,id==null?prior?.pack:'',target)
  }
  function setScope(value,pack='',id){
    scope=value
    $('scope').replaceChildren(...Object.entries(tabs[page]).map(([key,name])=>{
      const b=document.createElement('button')
      b.textContent=name
      b.classList.toggle('active',scope===key)
      b.onclick=()=>setScope(key)
      return b
    }))
    const combo=$('archive')
    combo.replaceChildren(new Option({mesh:'所有资源包',item:'全部类型',troop:'全部阵营'}[page],''))
    if(page==='mesh')data.summary.archives.forEach((a,i)=>{
      if(scope==='all'||scope===a.origin)combo.add(new Option(a.file,String(i)))
    })
    if(page==='troop')for(const f of roster.factions)combo.add(new Option(f.name,String(f.index)))
    if(page==='item')kinds.forEach((k,i)=>{if(roster.items.some(it=>it.kind===i&&inScope(it)))combo.add(new Option(k,String(i)))})
    combo.value=pack??''
    filter(id)
  }
  function inScope(m){
    if(scope==='all')return true
    if(page==='mesh')return data.summary.archives[m.source].origin===scope
    if(page==='troop')return !!(m.flags&16)===(scope==='hero')
    return scope==='weapon'?['melee','ranged','ammo','shield'].includes(m.slot):m.kind>=12&&m.kind<=15
  }
  function searchText(m){
    if(page==='mesh')return [m.name,m.material,data.summary.archives[m.source].file]
    const extra=page==='item'?[kinds[m.kind],...m.models.map(x=>x.name)]:[roster.factions[m.faction]?.name]
    return [m.id,m.label,m.name,...extra]
  }
  function filter(target){
    const q=normalize($('search').value),pack=$('archive').value
    filtered=[]
    groups[page].forEach((m,i)=>{
      if(!inScope(m))return
      const group=page==='mesh'?m.source:page==='troop'?m.faction:m.kind
      if(pack!=='' && group!==Number(pack))return
      if(page==='mesh'&&!$('lod').checked&&/\.lod\d/i.test(m.name))return
      if(q && String(i)!==q.replace(/^#/,'') && !searchText(m).some(s=>s&&normalize(s).includes(q)))return
      filtered.push(i)
    })
    $('count').textContent=filtered.length.toLocaleString()
    $('spacer').style.height=filtered.length*height+'px'
    const at=Math.max(0,filtered.indexOf(target))
    box.scrollTop=Math.max(0,(at-3)*height)
    choose(filtered[at]??-1)
  }
  function choose(id){
    selected=id
    draw()
    onSelect(page,selected)
  }
  function row(id,y){
    const record=groups[page][id],b=document.createElement('button')
    b.className='row '+page+(id===selected?' active':'')
    b.style.top=y*height+'px'
    b.style.height=height+'px'
    b.setAttribute('role','option')
    b.setAttribute('aria-selected',String(id===selected))
    b.title=page==='mesh'?record.name+' / '+data.summary.archives[record.source].file:record.id+' / '+record.label
    b.onclick=()=>{choose(id);box.focus({preventScroll:true})}
    if(page==='mesh'){
      b.innerHTML='<i>'+icon('cube')+'</i><span></span>'
      b.lastChild.textContent=record.name
    }else{
      const faction=roster.factions[record.faction]
      b.innerHTML='<i></i><span><b></b><code></code></span><small></small>'
      b.firstChild.style.background=faction?.color??'#8292a6'
      b.querySelector('b').textContent=record.name
      b.querySelector('code').textContent=(page==='troop'?faction?.name??'未分配':kinds[record.kind]??'其他')+'  ·  #'+id
      b.lastChild.textContent=page==='troop'?'Lv.'+record.level:slots[record.slot]
    }
    return b
  }
  function draw(){
    const top=Math.max(0,Math.floor(box.scrollTop/height)-2)
    const rows=filtered.slice(top,top+Math.ceil(box.clientHeight/height)+5)
    $('spacer').replaceChildren(...rows.map((id,i)=>row(id,top+i)))
  }
  box.onscroll=draw
  new ResizeObserver(draw).observe(box)
  box.onkeydown=e=>{
    if(!['ArrowUp','ArrowDown'].includes(e.key))return
    e.preventDefault()
    const i=filtered.indexOf(selected)+(e.key==='ArrowDown'?1:-1)
    if(filtered[i]===undefined)return
    box.scrollTop=Math.max((i+1)*height-box.clientHeight,Math.min(i*height,box.scrollTop))
    choose(filtered[i])
  }
  $('archive').onchange=$('lod').onchange=$('search').oninput=()=>filter()
  for(const b of $('pages').children)b.onclick=()=>go(b.dataset.page)
  return {load,go}
}
