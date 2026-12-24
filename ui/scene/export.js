/*
 * [INPUT]: Rust 一次性出图请求、角色、无试穿物品与共享坐标的网格组
 * [OUTPUT]: PNG 像素或明确的失败原因
 * [POS]: 无界面出图与桌面共用同一套场景和着色器
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import { createViewport } from '../viewport.js'
import { createActor } from './actor.js'
import { createAssets } from './assets.js'
import { assemble } from '../meshes/assembly.js'
import { suggested, horseAction, supports } from '../workbench/player.js'

async function exportedMesh(job, view, invoke, warnings) {
  const bundle = assemble(job.meshes, invoke, createAssets(invoke), view.draw)
  await bundle.ready
  for (const error of bundle.errors) warnings.add(error)
  if (bundle.small) warnings.add('大量网格使用小尺寸贴图')
  view.orientation(job.orientation)
  bundle.oblique = job.oblique
  view.show(bundle)
}

async function exportedActors(job, view, invoke, warnings) {
  const library = await invoke('load_project', { mode: 'startup' })
  const assets = createAssets(invoke)
  const actions = new Map(library.roster.actions.map((a) => [a.name, a.variants]))
  async function sequence(name, rig, index, required = false) {
    if (name === 'bind') return null
    const rows = actions.get(name) ?? []
    const valid = (part) => supports(library, rig, part)
    const segment = index == null ? rows.find(valid) : rows[index]
    if (!valid(segment)) {
      const message = '无法加载动作 ' + name + (index == null ? '' : ' 变体 ' + index)
      if (required) throw new Error(message)
      warnings.add(message)
      return null
    }
    return { ...segment, data: await invoke('animation', { id: segment.clip }) }
  }
  const actors = job.plans.map((plan) => createActor(library, plan, assets, view.draw, job))
  view.display(actors)
  await Promise.all(
    actors.map(async (actor, i) => {
      let key = job.action ?? suggested(job.plans[i], job.mounted)
      let clip = await sequence(key, actor.rig, job.variant, job.action != null || job.variant != null)
      if (!clip && !job.action && key !== 'stand') {
        key = 'stand'
        clip = await sequence(key, actor.rig)
      }
      if (!clip) key = 'bind'
      const horse = job.mounted ? await sequence(horseAction(key), actor.mount) : null
      await actor.ready
      actor.pose(clip, horse, job.phase)
      let visible = false
      actor.group.traverseVisible((obj) => {
        if (obj.isMesh) visible = true
      })
      if (!visible) throw new Error('没有可绘制的网格')
      for (const err of actor.errors) warnings.add(err)
    }),
  )
}

export async function exportScene(job, invoke, host) {
  const warnings = new Set()
  let image = '',
    error = ''
  try {
    const view = createViewport(host)
    if (job.meshes.length) await exportedMesh(job, view, invoke, warnings)
    else await exportedActors(job, view, invoke, warnings)
    view.material(job.mode)
    image = view.exportImage(job)
  } catch (e) {
    error = String(e)
  }
  await invoke('finish_export', { image, error, warnings: [...warnings] })
}
