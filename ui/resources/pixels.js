/*
 * [INPUT]: DDS 解码像素、通道和缩放模式
 * [OUTPUT]: 单帧与多帧贴图的通道画布、播放和当前帧导出目标
 * [POS]: 材质与贴图共用的平面视口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import { decodePixels } from '../scene/assets.js'
const $ = (id) => document.getElementById(id)
export function plane(pixels, channel) {
  const rgba = new Uint8ClampedArray(pixels)
  if (channel === 'rgba') return rgba
  const ch = channel === 'rgb' ? -1 : 'rgba'.indexOf(channel)
  for (let i = 0; i < rgba.length; i += 4) {
    if (ch >= 0) rgba[i] = rgba[i + 1] = rgba[i + 2] = pixels[i + ch]
    rgba[i + 3] = 255
  }
  return rgba
}

export function createPixels(invoke) {
  const canvas = $('imageCanvas')
  let data,
    selected,
    timer,
    serial = 0,
    playing = false
  const controls = $('imageSequence'),
    play = $('sequencePlay'),
    seek = $('sequenceSeek')
  function pause() {
    playing = false
    clearTimeout(timer)
    play.textContent = '▶'
    play.setAttribute('aria-label', '播放贴图序列')
  }
  function clear() {
    pause()
    controls.hidden = true
    play.onclick = seek.oninput = null
    serial++
    data = selected = null
    canvas.hidden = true
    if (canvas.width > 1) canvas.width = canvas.height = 1
    $('imageStats').textContent = $('imageError').textContent = ''
  }
  function paint() {
    if (!data) return
    const { width, height, pixels } = data
    const rgba = plane(pixels, $('channels').value)
    canvas.width = width
    canvas.height = height
    canvas.getContext('2d').putImageData(new ImageData(rgba, width, height), 0, 0)
    canvas.hidden = false
  }
  function fit(value) {
    $('fitImage').classList.toggle('active', value)
    $('pixelSize').classList.toggle('active', !value)
    $('imageScroll').classList.toggle('actual', !value)
  }
  $('fitImage').onclick = () => fit(true)
  $('pixelSize').onclick = () => fit(false)
  $('channels').onchange = paint
  async function read(id, entry, missing) {
    const generation = ++serial
    if (!entry?.file) {
      $('imageError').textContent = missing
      canvas.hidden = true
      $('imageStats').textContent = ''
      data = selected = null
      pause()
      return false
    }
    if (!data) $('imageError').textContent = '正在解码贴图…'
    try {
      const [raw, info] = await Promise.all([invoke('read_dds', { id }), invoke('image_info', { id })])
      if (generation !== serial) return
      data = decodePixels(raw)
      selected = { texture: id, name: entry.file.replace(/\.dds$/i, '') }
      paint()
      $('imageError').textContent = ''
      const size = info.width + ' × ' + info.height
      const scaled = info.width === data.width ? '' : '　·　预览 ' + data.width + ' × ' + data.height
      $('imageStats').title = $('imageStats').textContent =
        entry.file + '　·　' + info.format + '　·　' + size + scaled + '　·　' + info.levels + ' 级'
      $('pixelSize').textContent = scaled ? '预览 1∶1' : '1∶1'
      return true
    } catch (e) {
      if (generation !== serial) return
      pause()
      selected = data = null
      canvas.hidden = true
      $('imageStats').textContent = ''
      $('imageError').textContent = String(e)
      return false
    }
  }

  function show(id, images) {
    clear()
    const asset = images[id],
      frames = asset?.frames
    if (!frames?.length) return read(id, asset, '未匹配到 DDS 文件')
    const end = frames.length - 1
    controls.hidden = false
    seek.max = end
    function label(i) {
      seek.value = i
      $('sequencePosition').textContent = '帧 ' + i + ' / ' + end
    }
    async function render(i) {
      const current = frames[i]
      const done = await read(current, images[current], '缺少 ' + asset.name + '_' + i + '.dds')
      if (done === undefined) return
      label(i)
      if (done && playing) timer = setTimeout(() => render((i + 1) % frames.length), 90)
    }
    seek.oninput = () => {
      pause()
      render(Number(seek.value))
    }
    play.onclick = () => {
      if (playing) return pause()
      playing = true
      play.textContent = 'Ⅱ'
      play.setAttribute('aria-label', '暂停贴图序列')
      render((Number(seek.value) + 1) % frames.length)
    }
    label(0)
    return render(0)
  }
  return {
    show,
    clear,
    get selected() {
      return selected
    },
  }
}
