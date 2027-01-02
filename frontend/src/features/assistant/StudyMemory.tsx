import {useState} from 'react'
import {NotebookPen, RefreshCw, X} from 'lucide-react'
import {api} from '@/app/api'
import {Switch} from '@/shared/ui/switch'

type Note = {text: string; shared: boolean; revision: string}

export function StudyMemory({courseId, course}: {courseId: string; course: string}) {
  const path = '/study-memory/' + encodeURIComponent(courseId)
  const [open, setOpen] = useState(false)
  const [saved, setSaved] = useState<Note>()
  const [draft, setDraft] = useState<Note>()
  const [busy, setBusy] = useState(false)
  const [status, setStatus] = useState('')
  const dirty = draft?.text !== saved?.text || draft?.shared !== saved?.shared
  async function sync(next?: Note) {
    if (!next && dirty && !window.confirm('重新读取会放弃未保存的修改，继续吗？')) return
    setBusy(true)
    setStatus('')
    try {
      const result = await api<Note>(path, next && {method: 'PUT', body: JSON.stringify(next)})
      setSaved(result)
      setDraft(result)
      if (next) setStatus('已保存，下次提问时生效')
    } catch (e) {
      setStatus(e instanceof Error ? e.message : '读写失败')
    } finally { setBusy(false) }
  }
  function toggle() {
    if (open && dirty && !window.confirm('放弃未保存的修改？')) return
    if (!open) void sync()
    else setDraft(saved)
    setOpen(!open)
  }
  return <>
    <button type="button" className="wb-btn wb-btn-secondary wb-btn-sm" disabled={busy}
      aria-expanded={open} onClick={toggle}><NotebookPen size={14}/>学习记忆</button>
    {open && <section className="wb-study-note" aria-label="课程学习记忆">
      <header className="flex items-center gap-2">
        <strong className="mr-auto">{course} · 学习记忆</strong>
        <button aria-label="重新读取" title="重新读取" disabled={busy} onClick={() => void sync()}><RefreshCw size={16}/></button>
        <button aria-label="关闭记忆" disabled={busy} onClick={toggle}><X size={18}/></button>
      </header>
      {draft && <>
        <p>本课程提问时会把笔记发给所选模型。只记录学习进度、薄弱点和讲解偏好。</p>
        <textarea aria-label="学习笔记" rows={5} maxLength={2000} disabled={busy}
          value={draft.text} placeholder="例如：已复习到第 6 讲。下次先讲速度瞬心，再做两道判断题。"
          onChange={e => {setDraft({...draft, text:e.target.value}); setStatus('')}}/>
        <label className="flex items-center gap-2 font-medium">
          <Switch checked={draft.shared} disabled={busy} onCheckedChange={shared => {setDraft({...draft, shared}); setStatus('')}}/>
          允许 Codex 通过 MCP 读取和追加
        </label>
        <p>仅共享本课程笔记。需连接学习记忆 MCP，关闭后停止后续访问。</p>
        <div className="flex items-center gap-2">
          <button className="wb-btn wb-btn-ghost wb-btn-sm" disabled={busy || !saved?.text && !saved?.shared}
            onClick={() => {if (window.confirm('清空本课程笔记并关闭共享？')) void sync({...draft,text:'',shared:false})}}>清空并关闭共享</button>
          <span className="ml-auto text-xs">{draft.text.length} / 2000</span>
          <button className="wb-btn wb-btn-primary wb-btn-sm" disabled={busy || !dirty} onClick={() => void sync(draft)}>保存记忆</button>
        </div>
      </>}
      <span role="status">{busy ? '正在同步…' : status}</span>
    </section>}
  </>
}
