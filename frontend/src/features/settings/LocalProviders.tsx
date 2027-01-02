import {useEffect, useState} from 'react'
import {RefreshCw} from 'lucide-react'
import {api} from '@/app/api'
import {useApp} from '@/app/store'
import {SearchSelect} from '@/shared/ui/search-select'

type Provider = {id: string; label: string; binary?: string; status: string; models: string[]}
type Selection = {provider?: string; model?: string}
type Scan = {providers: Provider[]; selected: Selection | null}

export function LocalProviders() {
  const {state, refresh, notify} = useApp()
  const [scan, setScan] = useState<Scan>()
  const [models, setModels] = useState<Record<string, string>>({})
  const [revision, setRevision] = useState(0)
  const [busy, setBusy] = useState(true)
  const [error, setError] = useState('')
  const owner = state?.auth.profile.owner

  useEffect(() => {
    let active = true
    setBusy(true)
    setError('')
    api<Scan>('/model/local', {method: 'POST'}).then(result => {
      if (!active) return
      setScan(result)
      const selected = result.selected
      setModels(Object.fromEntries(result.providers.map(p => [
        p.id, selected?.provider === p.id && selected.model && p.models.includes(selected.model)
          ? selected.model : p.models[0] ?? '',
      ])))
    }).catch(e => {
      if (active) setError(e instanceof Error ? e.message : '检测失败')
    }).finally(() => { if (active) setBusy(false) })
    return () => { active = false }
  }, [revision, owner])

  async function useSource(provider: string) {
    setBusy(true)
    setError('')
    try {
      const selected = await api<Selection>('/model/local', {
        method: 'PUT', body: JSON.stringify({provider, model: models[provider]}),
      })
      setScan(s => s && {...s, selected})
      await refresh()
      notify(provider === 'api' ? '学习助手已切回 API 配置' : '已更新学习助手模型', 'success')
    } catch (e) {
      setError(e instanceof Error ? e.message : '切换失败')
    } finally {
      setBusy(false)
    }
  }

  const current = scan?.selected
  return <section className="wb-setting-group mb-6" aria-labelledby="local-models">
    <header className="wb-setting-group-head">
      <h2 className="wb-setting-group-title" id="local-models">学习助手 · 本机模型</h2>
      <button className="wb-btn wb-btn-secondary wb-btn-sm" disabled={busy} onClick={() => setRevision(n => n + 1)}>
        <RefreshCw size={13} className={busy ? 'wb-spin' : ''} />{busy ? '处理中…' : '重新检测'}
      </button>
    </header>
    <div className="wb-setting-list">
      {scan?.providers.map(p => {
        const selected = current?.provider === p.id
        const same = selected && current.model === models[p.id]
        return <div key={p.id} className="wb-setting-row flex-wrap">
          <div className="wb-setting-label">
            <span className="wb-setting-label-title">{p.label}{selected && ' · 使用中'}</span>
            <span className="wb-setting-label-hint">{p.binary && p.binary + " · "}{p.status}{p.models.length > 0 && ' · ' + p.models.length + ' 个模型'}</span>
          </div>
          {p.models.length > 0 && <div className="flex min-w-0 max-w-full flex-wrap items-center gap-2">
            <div className="w-56 max-w-full">
              <SearchSelect id={'local-model-' + p.id} name={p.id} label={p.label + ' 模型'}
                placeholder="选择模型" options={p.models.map(id => ({value: id, label: id}))}
                value={models[p.id] || ''} resetSearchOnClose
                onChange={value => { if (value) setModels(old => ({...old, [p.id]: value})) }} />
            </div>
            <button className="wb-btn wb-btn-primary wb-btn-sm" disabled={busy || !owner || same}
              onClick={() => void useSource(p.id)}>{same ? '已启用' : selected ? '更换模型' : '用于问答'}</button>
          </div>}
        </div>
      })}
      <div className="wb-setting-row flex-wrap">
        <div className="wb-setting-label">
          <span className="wb-setting-label-title">{!owner ? '登录北航账号后可保存选择' :
            current?.provider ? '当前问答模型 · ' + current.model : '学习助手沿用下方 API 配置'}</span>
          <span className="wb-setting-label-hint">Codex 会向云端发送问题、相关课堂资料和附件，并使用登录账号的额度。后台任务仍使用下方 API 配置。</span>
        </div>
        {current?.provider && <button className="wb-btn wb-btn-secondary wb-btn-sm" disabled={busy}
          onClick={() => void useSource('api')}>切回 API</button>}
      </div>
    </div>
    {error && <p role="alert" className="mt-2 text-sm text-red-700">{error}</p>}
  </section>
}
