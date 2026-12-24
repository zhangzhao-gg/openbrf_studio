/*
 * [INPUT]: 静态网格装配、资源索引、三维视口、Tauri 命令和导航
 * [OUTPUT]: createStage 管理换装、部件导航、并排对比、播放和可重现的试穿参数
 * [POS]: 浏览器、角色装配与属性栏之间的协调层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import { assemble } from '../meshes/assembly.js'
import { slots } from './browser.js'
import { createAssets } from '../scene/assets.js'
import { createActor } from '../scene/actor.js'
import { createPlayer } from './player.js'
import { createInspector } from './inspector.js'

const $ = (id) => document.getElementById(id)
const notify = (text) => {
  $('notice').textContent = text
}
export function createStage(library, view, invoke, go, dialog) {
  const assets = createAssets(invoke)
  const player = createPlayer(library, invoke, notify)
  const inspector = createInspector(library, { go, dialog, change })
  let bareBundle,
    selection,
    pinned,
    revision = 0,
    subject = null,
    current,
    errors
  const picked = $('pickedPart')
  function identify({ detail: part }) {
    picked.replaceChildren()
    picked.hidden = !part
    if (!part) return
    function jump(title, page, id) {
      const b = document.createElement('button')
      b.textContent = title + '  ↗'
      b.title = '打开 ' + title
      b.onclick = () => go(page, id)
      picked.append(b)
    }
    picked.append(slots[part.slot] ?? part.slot)
    if (part.item != null) jump(library.roster.items[part.item].name, 'item', part.item)
    jump(library.meshes[part.mesh].name, 'mesh', part.mesh)
  }
  $('viewport').addEventListener('studio-part', identify)
  function change(fn, pose = false) {
    const next = structuredClone(selection)
    fn(next)
    return run(next, { keep: true, pose })
  }
  function select(page, id, requested = {}) {
    const next = { [page]: id, hand: 'auto', seed: 0, overrides: {}, ...requested.selection }
    if (page === 'item' && next.wearer === undefined) {
      next.bare ??= library.roster.items[id].slot === 'other'
      next.wearer = next.bare
        ? null
        : (library.roster.troops.find(
            (t) =>
              t.inventory.includes(id) &&
              t.inventory.some((i) => library.roster.items[i]?.slot === 'body'),
          )?.index ?? null)
    }
    return run(next, { requested })
  }
  function captions(label) {
    const box = $('captions')
    $('pin').textContent = pinned ? '取消对比' : '固定对比'
    $('pin').classList.toggle('active', !!pinned)
    box.hidden = !pinned
    if (!pinned) return
    const names = [pinned.label, label]
    box.replaceChildren(
      ...names.map((name) => {
        const b = document.createElement('b')
        b.textContent = name
        return b
      }),
    )
  }
  async function run(next, { keep = false, pose = false, requested = {} } = {}) {
    picked.hidden = true
    const ticket = ++revision
    if (bareBundle) {
      view?.clear()
      bareBundle.dispose()
      bareBundle = null
      keep = false
    }
    player.stop()
    $('pin').disabled = true
    const before = subject
    subject =
      next.troop != null ? library.roster.troops[next.troop] : library.roster.items[next.item]
    selection = next
    $('name').textContent = subject.name
    $('file').textContent = subject.id
    $('pick').hidden = true
    $('viewport').classList.add('busy')
    notify('')
    try {
      const plan = await invoke('preview', { selection: next })
      if (ticket !== revision) return
      $('hand').value = next.hand
      const mounted =
        plan.outfit.worn.horse != null && (requested.mounted ?? (!keep || $('mounted').checked))
      const reframe = !keep || mounted !== current?.mounted
      $('mountedLabel').hidden = plan.outfit.worn.horse == null
      $('mounted').checked = mounted
      inspector.show(plan, before !== subject)
      captions(subject.name)
      if (!view) {
        notify('WebGL 2 不可用，只显示装备信息')
        return
      }
      for (const id of ['transport', 'pin', 'direction']) $(id).hidden = plan.outfit.bare
      for (const id of ['orientation', 'axes']) $(id).hidden = !plan.outfit.bare
      if (plan.outfit.bare) {
        player.clear()
        view.clear()
        pinned = current = null
        captions(subject.name)
        const ids = plan.outfit.parts.map((p) => p.mesh)
        if (!ids.length) return notify(plan.outfit.warnings.join(' · ') || '没有可显示的模型')
        const bundle = (bareBundle = assemble(ids, invoke, assets, view.draw))
        await bundle.ready
        if (ticket !== revision) return
        bundle.item = true
        bundle.oblique = subject.slot === 'other'
        view.show(bundle)
        errors = [...bundle.errors, ...plan.outfit.warnings]
        if (errors.length) {
          $('pick').hidden = false
          $('pick').textContent = errors.length + ' 项预览提示'
        }
        return plan
      }
      const actor = createActor(library, plan, assets, view.draw, { mounted })
      current = actor
      view.display(pinned ? [pinned.actor, actor] : [actor], !reframe)
      if (reframe) {
        $('direction').value = String(requested.angle ?? 0)
        view.frameActors(((requested.angle ?? 0) * Math.PI) / 180)
      }
      const loading = player.load(actor, plan, pinned, keep && !pose && !reframe, requested)
      await Promise.all([actor.ready, loading])
      if (ticket !== revision) return
      if (reframe) view.frameActors((Number($('direction').value) * Math.PI) / 180)
      errors = [...actor.errors]
      if (errors.length) {
        $('pick').textContent = errors.length + ' 项预览提示'
        $('pick').hidden = false
      }
      return plan
    } catch (e) {
      if (ticket === revision) notify(String(e))
    } finally {
      if (ticket === revision) {
        $('pin').disabled = !current
        $('viewport').classList.remove('busy')
      }
    }
  }
  function clear() {
    revision++
    bareBundle?.dispose()
    bareBundle = null
    player.clear()
    current = pinned = subject = selection = null
    view?.clear()
    $('viewport').classList.remove('busy')
    picked.hidden = $('pick').hidden = $('captions').hidden = true
    notify('')
  }
  $('pick').onclick = () => dialog('预览提示', errors.join('\n'))
  $('pin').onclick = () => {
    if (!player.active) return
    pinned = pinned ? null : { ...player.active, label: subject.name }
    run(selection)
  }
  $('hand').onchange = () =>
    change((s) => {
      s.hand = $('hand').value
    }, true)
  $('mounted').onchange = () => run(selection, { keep: true, pose: true })
  $('direction').onchange = () => view?.frameActors((Number($('direction').value) * Math.PI) / 180)
  function dispose() {
    clear()
    assets.clear()
    $('viewport').removeEventListener('studio-part', identify)
  }
  return {
    select,
    clear,
    dispose,
    toggle: player.toggle,
    get snapshot() {
      const pose = player.active
        ? {
            action: $('action').value,
            variant: $('variant').selectedIndex,
            phase: player.phase,
            mounted: !!current?.mounted,
          }
        : undefined
      return { selection, pose }
    },
    get errors() {
      return errors
    },
  }
}
