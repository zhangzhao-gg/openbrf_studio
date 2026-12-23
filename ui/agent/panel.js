/*
 * [INPUT]: 桌面 agent_info、当前选择快照、共用对话框和本机剪贴板
 * [OUTPUT]: 一键复制当前调用、查看只读命令、复制独立 Skill 或手动选择文本
 * [POS]: 顶栏与本地 Agent 之间的用户主动交接入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
import { makeBrief } from './brief.js'
const $ = (id) => document.getElementById(id)

async function write(text) {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text)
      return true
    }
  } catch {
    /* 部分系统 WebView 仅允许同步复制。 */
  }
  const field = document.createElement('textarea')
  field.className = 'copyBuffer'
  field.value = text
  const focus = document.activeElement
  document.querySelector('dialog[open]')?.append(field)
  if (!field.isConnected) document.body.append(field)
  field.focus({ preventScroll: true })
  field.select()
  try {
    return document.execCommand('copy')
  } catch {
    return false
  } finally {
    field.remove()
    focus?.focus({ preventScroll: true })
  }
}

const explanations = {
  text: '包含本机程序、MOD、本体路径和所选资源。粘贴给能运行本机命令的 Agent，例如「检查这些资源缺少哪些贴图」。首次查询只读。',
  skill: '可直接发给协作者，也能保存为 openbrf-studio/SKILL.md。此版本不包含本机路径或当前资源。',
  command: '这条命令可以直接在本机终端运行，只读取磁盘上的数据。文件改动后，请先在 Studio 重新扫描。',
}

export function createAgentPanel(invoke, dialog, snapshot) {
  const copy = $('copyAgent'),
    menu = $('agentMenu'),
    toast = $('agentNotice')
  let runtime,
    timer,
    request = 0
  const current = () => makeBrief(runtime, snapshot())
  function suspend() {
    request++
    copy.disabled = menu.disabled = true
    toast.hidden = true
  }
  function notice(text) {
    clearTimeout(timer)
    toast.textContent = text
    toast.hidden = false
    timer = setTimeout(() => (toast.hidden = true), 3800)
  }
  async function refresh() {
    const ticket = ++request
    try {
      const info = await invoke('agent_info')
      if (ticket !== request) return
      if (!info?.skill || !info.program) throw new Error('缺少本机调用说明')
      runtime = info
      copy.disabled = menu.disabled = false
      copy.title = info.module
        ? '复制 Skill、项目路径和当前选择，粘贴给本机 Agent'
        : '复制不含本机路径的通用 Skill'
    } catch (e) {
      if (ticket === request) notice('Agent 调用信息不可用 · ' + String(e))
    }
  }
  function preview(brief, manual = false) {
    const panel = $('agentPanel').content.firstElementChild.cloneNode(true)
    const field = panel.querySelector('textarea'),
      note = panel.querySelector('.agentExplain')
    const status = panel.querySelector('.agentFeedback'),
      confirm = panel.querySelector('.agentConfirm')
    const tabs = panel.querySelectorAll('[data-copy]')
    const source = { ...brief, skill: runtime.skill }
    panel.querySelector('.agentSubject').textContent = brief.label
    function select(key) {
      for (const tab of tabs) tab.setAttribute('aria-pressed', String(tab.dataset.copy === key))
      field.value = source[key]
      field.scrollTop = 0
      note.textContent = explanations[key]
      status.textContent = ''
      confirm.textContent = { text: '复制给 Agent', skill: '复制通用 Skill', command: '复制只读命令' }[
        key
      ]
    }
    function fallback() {
      field.focus()
      field.select()
      status.textContent = '已选中文本，请按 ⌘C 或 Ctrl+C 复制'
    }
    for (const tab of tabs) {
      tab.hidden = !brief.command && tab.dataset.copy !== 'skill'
      tab.onclick = () => select(tab.dataset.copy)
    }
    confirm.onclick = async () => {
      if (await write(field.value)) status.textContent = '已复制到剪贴板'
      else fallback()
    }
    select(brief.command ? 'text' : 'skill')
    toast.hidden = true
    dialog('交给 Agent', panel)
    if (manual) fallback()
  }
  copy.onclick = async () => {
    const brief = current()
    if (!(await write(brief.text))) return preview(brief, true)
    notice('已复制 ' + brief.label + '　·　粘贴给你的 Agent')
  }
  menu.onclick = () => preview(current())
  return { refresh, suspend }
}
