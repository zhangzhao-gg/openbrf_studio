/*
 * [INPUT]: 动作段、已装配角色与 BRF 动画查询
 * [OUTPUT]: 公用动作选择、播放、逐帧定位和双角色同步
 * [POS]: 视口下方的时间轴控制
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
const $ = (id) => document.getElementById(id)
const presets = {
  stand: '站立',
  stand_unarmed: '徒手待机',
  stand_single: '单手待机',
  stand_greatsword: '双手待机',
  stand_staff: '长杆待机',
  stand_crossbow: '长枪待机',
  walk_forward: '向前行走',
  run_forward: '向前跑动',
  ready_musket: '步枪瞄准',
  release_musket: '步枪射击',
  reload_musket: '步枪装填',
  ready_pistol: '手枪瞄准',
  release_pistol: '手枪射击',
  reload_pistol: '手枪装填',
  ready_bow: '拉弓',
  release_bow: '放箭',
  ready_crossbow: '弩瞄准',
  ready_slashright_twohanded: '双手举刀',
  release_slashright_twohanded: '双手挥刀',
  ready_slashright_onehanded: '单手举刀',
  release_slashright_onehanded: '单手挥刀',
  ride_0: '骑乘站立',
  ride_1: '缓行',
  ride_2: '小跑',
  ride_3: '快跑',
  ride_4: '冲刺',
}
export function horseAction(key) {
  if (key === 'bind') return 'bind'
  return /^ride_[1-4]$/.test(key) ? 'horse_pace_' + key.slice(-1) : 'horse_stand'
}

export function supports(library, rig, segment) {
  return (
    !!rig &&
    segment?.clip != null &&
    segment.seconds > 0 &&
    library.animations[segment.clip]?.bones === rig.bones.length
  )
}

export function suggested(plan, mounted) {
  if (mounted) return 'ride_0'
  const it = plan.equipment[plan.outfit.hand]
  return (
    {
      2: 'stand_single',
      3: 'stand_greatsword',
      4: 'stand_staff',
      8: 'stand',
      9: 'stand_crossbow',
      17: 'stand_crossbow',
    }[it?.kind] ?? 'stand'
  )
}
export function createPlayer(library, invoke, notify) {
  const cache = new Map()
  const actions = new Map(library.roster.actions.map((a) => [a.name, a.variants]))
  let current,
    pinned,
    playing = false,
    phase = 0,
    frame,
    lastTime,
    rev = 0
  const action = $('action'),
    variant = $('variant')
  const stop = () => {
    playing = false
    cancelAnimationFrame(frame)
    $('play').textContent = '▶'
    $('play').setAttribute('aria-label', '播放动作')
  }
  function show() {
    for (const a of [current, pinned]) if (a) a.actor.pose(a.clip, a.horse, phase)
    $('progress').value = Math.round(phase * 1000)
    $('time').textContent = (phase * (current?.clip?.seconds || 0)).toFixed(2) + ' s'
  }
  function tick(now) {
    const seconds = current?.clip?.seconds
    if (!playing || !seconds) return stop()
    phase = (phase + (now - lastTime) / 1000 / seconds) % 1
    lastTime = now
    show()
    frame = requestAnimationFrame(tick)
  }
  function toggle() {
    if (playing) return stop()
    if (!current?.clip) return
    playing = true
    $('play').textContent = 'Ⅱ'
    $('play').setAttribute('aria-label', '暂停动作')
    lastTime = performance.now()
    frame = requestAnimationFrame(tick)
  }
  function options(actor, preferred, number) {
    const useful = (s) => supports(library, actor.rig, s)
    const has = (k) => actions.get(k)?.some(useful)
    const keys = Object.keys(presets).filter((k) => has(k) && k.startsWith('ride_') === actor.mounted)
    const choices = document.createElement('optgroup')
    choices.label = '动作表'
    for (const [id] of actions) {
      if (keys.includes(id) || !has(id) || id.startsWith('unused')) continue
      choices.append(new Option(id, id))
    }
    action.replaceChildren(
      ...keys.map((k) => new Option(presets[k], k)),
      new Option('绑定姿势', 'bind'),
      choices,
    )
    action.value = has(preferred) || preferred === 'bind' ? preferred : has('stand') ? 'stand' : 'bind'
    variants(number)
  }
  function variants(number = 0) {
    const rows = actions.get(action.value) ?? []
    variant.replaceChildren(
      ...rows.map((s, i) => {
        const option = new Option('变体 ' + (i + 1), i)
        option.disabled = !supports(library, current?.actor.rig, s)
        return option
      }),
    )
    variant.hidden = rows.length <= 1
    const target = variant.options[number]
    variant.selectedIndex =
      target && !target.disabled ? number : [...variant.options].findIndex((o) => !o.disabled)
  }
  async function sequence(key, i) {
    const s = actions.get(key)?.[i]
    if (s?.clip == null) return null
    if (!cache.has(s.clip)) {
      if (cache.size >= 6) cache.delete(cache.keys().next().value)
      cache.set(s.clip, invoke('animation', { id: s.clip }))
    }
    return { ...s, data: await cache.get(s.clip) }
  }
  async function apply(at = 0) {
    const token = ++rev
    stop()
    if (!current) return
    phase = at
    $('play').disabled = $('progress').disabled = true
    const key = action.value
    const horse = horseAction(key)
    const horseVariant =
      actions.get(horse)?.findIndex((s) => supports(library, current.actor.mount, s)) ?? -1
    try {
      const [a, h] = await Promise.all([
        sequence(key, variant.selectedIndex),
        current.actor.mounted && horseVariant >= 0 ? sequence(horse, horseVariant) : null,
      ])
      if (token !== rev) return
      current.clip = a
      current.horse = h
      $('play').disabled = $('progress').disabled = !a
      $('clipName').textContent = a ? a.animation + '  ·  ' + a.start + '–' + a.end : '骨骼绑定姿势'
      show()
    } catch (e) {
      if (token === rev) notify(String(e))
    }
  }
  function load(actor, plan, comparison, keep, requested = {}) {
    const prev = keep ? action.value : null
    const number = keep ? variant.selectedIndex : 0
    const at = keep ? phase : 0
    current = { actor }
    pinned = comparison
    options(
      actor,
      requested.action ?? prev ?? suggested(plan, actor.mounted),
      requested.variant ?? number,
    )
    return apply(requested.phase ?? at)
  }
  action.onchange = () => {
    variants()
    apply()
  }
  variant.onchange = () => apply()
  $('progress').oninput = () => {
    stop()
    phase = Number($('progress').value) / 1000
    show()
  }
  $('play').onclick = toggle
  function clear() {
    rev++
    stop()
    current = pinned = null
  }
  return {
    load,
    stop,
    clear,
    toggle,
    get active() {
      return current
    },
    get phase() {
      return phase
    },
  }
}
