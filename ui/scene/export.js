/*
 * [INPUT]: Rust 一次性出图请求、角色和网格
 * [OUTPUT]: PNG 像素或明确的失败原因
 * [POS]: 无界面出图与桌面共用同一套场景和着色器
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import {createViewport} from '../viewport.js'
import {createActor} from './actor.js'
import {createAssets,decodePixels} from './assets.js'
import {suggested} from '../workbench/player.js'

async function exportedMesh(job,view,invoke,warnings){
  const id=job.mesh
  const {mesh,materials}=await invoke('inspect_mesh',{id})
  view.show(await invoke('geometry',{id}),mesh.bounds)
  view.orientation(job.orientation)
  view.configure(materials[0])
  if(!materials.length)warnings.add('缺少材质 '+mesh.material)
  for(const map of materials[0]?.maps??[]){
    if(!['diffuse','normal','specular'].includes(map.slot))continue
    try{
      const {pixels,width,height}=decodePixels(await invoke('texture',{id,name:map.name}))
      view.paint(map.slot,pixels,width,height)
    }catch(e){warnings.add(map.name+' · '+String(e))}
  }
}

async function exportedActors(job,view,invoke,warnings){
  const library=await invoke('load_project',{mode:'startup'})
  const assets=createAssets(invoke)
  async function action(name,index){
    if(name==='bind')return null
    const segment=library.roster.actions.find(a=>a.name===name)?.variants[index]
    if(segment?.clip==null)throw new Error('无法加载动作 '+name+' 变体 '+index)
    return {...segment,data:await invoke('animation',{id:segment.clip})}
  }
  const actors=job.plans.map(plan=>createActor(library,plan,assets,view.draw,job))
  view.display(actors)
  await Promise.all(actors.map(async (actor,i)=>{
    const key=job.action??suggested(job.plans[i],job.mounted)
    const clip=await action(key,job.variant)
    const horse=job.mounted?await action(/^ride_[1-4]$/.test(key)?'horse_pace_'+key.slice(-1):'horse_stand',0):null
    await actor.ready
    actor.pose(clip,horse,job.phase)
    if(!actor.group.getObjectByProperty('isMesh',true))throw new Error('没有可绘制的网格')
    for(const err of actor.errors)warnings.add(err)
  }))
}

export async function exportScene(job,invoke,host){
  const warnings=new Set()
  let image='',error=''
  try{
    const view=createViewport(host)
    if(job.mesh!=null)await exportedMesh(job,view,invoke,warnings)
    else await exportedActors(job,view,invoke,warnings)
    view.material(job.mode)
    image=view.exportImage(job)
  }catch(e){error=String(e)}
  await invoke('finish_export',{image,error,warnings:[...warnings]})
}
