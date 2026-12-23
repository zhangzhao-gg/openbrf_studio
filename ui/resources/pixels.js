/*
 * [INPUT]: DDS 解码像素、通道和缩放模式
 * [OUTPUT]: 原色、无透明度颜色和单通道画布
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
    serial = 0
  function clear() {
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
  async function show(id, entry) {
    clear()
    const generation = serial
    if (!entry?.file) {
      $('imageError').textContent = '未匹配到 DDS 文件'
      return
    }
    $('imageError').textContent = '正在解码贴图…'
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
    } catch (e) {
      if (generation === serial) $('imageError').textContent = String(e)
    }
  }
  return {
    show,
    clear,
    get selected() {
      return selected
    },
  }
}
