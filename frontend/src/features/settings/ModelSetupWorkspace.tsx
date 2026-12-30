import {useEffect, useMemo, useRef, useState} from 'react'
import {
  ArrowLeft,
  ArrowRight,
  Check,
  CheckCircle2,
  ChevronRight,
  CircleAlert,
  ExternalLink,
  Eye,
  EyeOff,
  Loader2,
  PlugZap,
  RefreshCw,
  Search,
  SlidersHorizontal,
} from 'lucide-react'
import {api} from '@/app/api'
import {useApp} from '@/app/store'
import type {ModelListResponse, ModelTestResponse} from '@/app/types'
import {cn} from '@/shared/lib/utils'
import {PROVIDER_ICON_DATA_URI} from './providerIcons'
import {
  MODEL_PRESETS,
  type ModelPreset,
  type ModelPresetId,
  buildModelFingerprint,
  detectInitialPreset,
  detectPresetByUrl,
  getModelPreset,
  normalizeBaseUrl,
  resolveDisplayedModels,
} from './modelPresets'

type SetupView = 'home' | 'pick' | 'connect' | 'models'

function ProviderBadge({preset, size = 20}: {preset: ModelPreset; size?: number}) {
  const src = PROVIDER_ICON_DATA_URI[preset.id]
  return (
    <span className="wb-provider-icon" aria-hidden="true">
      {src ? (
        <img src={src} alt="" width={size} height={size} draggable={false} />
      ) : (
        <SlidersHorizontal size={size - 2} strokeWidth={1.8} />
      )}
    </span>
  )
}

function Stepper({
  activeStep,
  canReturnHome,
  onSelectStep,
  onReturnHome,
}: {
  activeStep: 1 | 2 | 3
  canReturnHome: boolean
  onSelectStep: (step: 1 | 2 | 3) => void
  onReturnHome: () => void
}) {
  const steps: {num: 1 | 2 | 3; label: string}[] = [
    {num: 1, label: '选择服务商'},
    {num: 2, label: 'API Key'},
    {num: 3, label: '选择模型'},
  ]

  return (
    <div className="wb-setup-stepper-bar">
      <ol className="wb-setup-stepper" aria-label="模型配置步骤">
        {steps.map((step, idx) => {
          const done = step.num < activeStep
          const current = step.num === activeStep
          const clickable = done
          return (
            <li key={step.num} className="wb-setup-step-item">
              {idx > 0 && (
                <span
                  className={cn('wb-setup-step-line', done && 'is-done')}
                  aria-hidden="true"
                />
              )}
              <button
                type="button"
                disabled={!clickable}
                className={cn(
                  'wb-setup-step-btn',
                  current && 'is-current',
                  done && 'is-done',
                )}
                aria-current={current ? 'step' : undefined}
                onClick={() => clickable && onSelectStep(step.num)}
              >
                <span className="wb-setup-step-circle" aria-hidden="true">
                  {done ? <Check size={11} strokeWidth={2.5} /> : step.num}
                </span>
                <span>{step.label}</span>
              </button>
            </li>
          )
        })}
      </ol>

      {canReturnHome && (
        <button
          type="button"
          className="wb-setting-ghost-btn"
          onClick={onReturnHome}
        >
          返回当前配置
        </button>
      )}
    </div>
  )
}

export function ModelSetupWorkspace() {
  const {state, refresh, notify} = useApp()
  const [initialized, setInitialized] = useState(false)
  const [view, setView] = useState<SetupView>('pick')
  const [presetId, setPresetId] = useState<ModelPresetId>('zhipu')
  const [baseUrl, setBaseUrl] = useState('')
  const [editingBaseUrl, setEditingBaseUrl] = useState(false)
  const [modelName, setModelName] = useState('')
  const [apiKey, setApiKey] = useState('')
  const [showKey, setShowKey] = useState(false)
  const [extraModels, setExtraModels] = useState('')
  const [advancedOpen, setAdvancedOpen] = useState(false)
  const [providerQuery, setProviderQuery] = useState('')
  const [modelQuery, setModelQuery] = useState('')

  const [probingModels, setProbingModels] = useState(false)
  const [fetchedModels, setFetchedModels] = useState<string[]>([])
  const [fetchStatus, setFetchStatus] = useState<{
    ok: boolean
    status?: string
    message: string
  } | null>(null)

  const [testing, setTesting] = useState(false)
  const [testResult, setTestResult] = useState<ModelTestResponse | null>(null)
  const [testFingerprint, setTestFingerprint] = useState('')
  const [saving, setSaving] = useState(false)
  const [confirmDisconnect, setConfirmDisconnect] = useState(false)
  const [disconnecting, setDisconnecting] = useState(false)
  const probeSeqRef = useRef(0)
  const testSeqRef = useRef(0)
  const mountedRef = useRef(true)

  const isConfigured = Boolean(state?.model.ready)
  const inConnectionFlow = view === 'connect' || view === 'models'

  function invalidateModelProbe() {
    probeSeqRef.current += 1
    setProbingModels(false)
  }

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
      probeSeqRef.current += 1
      testSeqRef.current += 1
    }
  }, [])

  useEffect(() => {
    if (state?.model && !initialized) {
      const initial = detectInitialPreset(state.model)
      const initialPreset = getModelPreset(initial.presetId)
      setPresetId(initial.presetId)
      setBaseUrl(initial.baseUrl)
      setModelName(initial.model)
      setExtraModels((state.model.assistant_models || []).join('\n'))
      setEditingBaseUrl(Boolean(initialPreset.expandBaseUrlByDefault))
      setView(state.model.ready ? 'home' : 'pick')
      setInitialized(true)
    }
  }, [state?.model, initialized])

  const savedPresetId = useMemo(
    () => detectPresetByUrl(state?.model.base_url ?? ''),
    [state?.model.base_url],
  )
  const savedPreset = useMemo(() => getModelPreset(savedPresetId), [savedPresetId])
  const preset = useMemo(() => getModelPreset(presetId), [presetId])

  const normalizedUrl = normalizeBaseUrl(baseUrl)
  const savedUrl = normalizeBaseUrl(state?.model.base_url ?? '')
  const reusingSavedKey = Boolean(
    state?.model.has_key && normalizedUrl && normalizedUrl === savedUrl,
  )
  const currentFingerprint = useMemo(
    () => buildModelFingerprint(normalizedUrl, modelName, apiKey, reusingSavedKey),
    [normalizedUrl, modelName, apiKey, reusingSavedKey],
  )
  const testIsCurrent = Boolean(testResult && testFingerprint === currentFingerprint)

  useEffect(() => {
    probeSeqRef.current += 1
    setProbingModels(false)
  }, [presetId, normalizedUrl, apiKey, inConnectionFlow])

  const filteredProviders = useMemo(() => {
    const q = providerQuery.trim().toLocaleLowerCase()
    if (!q) return MODEL_PRESETS
    return MODEL_PRESETS.filter(
      item =>
        item.label.toLocaleLowerCase().includes(q) ||
        item.id.toLocaleLowerCase().includes(q) ||
        item.recommendedModels.some(m => m.toLocaleLowerCase().includes(q)),
    )
  }, [providerQuery])

  const matchesPresetDefault =
    Boolean(preset.baseUrl) &&
    (normalizedUrl.toLowerCase() === normalizeBaseUrl(preset.baseUrl).toLowerCase() ||
      Boolean(
        preset.aliases?.some(
          alias => normalizedUrl.toLowerCase() === normalizeBaseUrl(alias).toLowerCase(),
        ),
      ))
  const showBaseUrlInput =
    Boolean(preset.expandBaseUrlByDefault) || editingBaseUrl || !matchesPresetDefault

  const allModelCandidates = useMemo(
    () => resolveDisplayedModels(fetchedModels, preset.recommendedModels),
    [fetchedModels, preset.recommendedModels],
  )

  const filteredModels = useMemo(() => {
    const q = modelQuery.trim().toLocaleLowerCase()
    if (!q) return allModelCandidates
    return allModelCandidates.filter(id => id.toLocaleLowerCase().includes(q))
  }, [allModelCandidates, modelQuery])

  const extraModelList = useMemo(
    () =>
      extraModels
        .split(/[\n,]+/)
        .map(s => s.trim())
        .filter(Boolean),
    [extraModels],
  )

  function selectProvider(nextId: ModelPresetId) {
    invalidateModelProbe()
    const nextPreset = getModelPreset(nextId)
    setPresetId(nextId)
    setFetchedModels([])
    setFetchStatus(null)
    setTestResult(null)
    setModelQuery('')
    if (nextId === savedPresetId && state?.model.base_url) {
      setBaseUrl(normalizeBaseUrl(state.model.base_url))
      setModelName(state.model.model || nextPreset.defaultModel)
      setEditingBaseUrl(Boolean(nextPreset.expandBaseUrlByDefault))
    } else if (nextPreset.isCustom) {
      setBaseUrl('')
      setModelName('')
      setEditingBaseUrl(true)
    } else {
      setBaseUrl(nextPreset.baseUrl)
      setModelName(nextPreset.defaultModel)
      setEditingBaseUrl(Boolean(nextPreset.expandBaseUrlByDefault))
    }
    setApiKey('')
    setShowKey(false)
    setView('connect')
  }

  function handleBaseUrlChange(nextUrl: string) {
    invalidateModelProbe()
    setBaseUrl(nextUrl)
    setFetchedModels([])
    setFetchStatus(null)
    const matched = detectPresetByUrl(nextUrl)
    if (matched !== 'custom') {
      setPresetId(matched)
    } else if (presetId !== 'custom') {
      setPresetId('custom')
    }
  }

  async function fetchProviderModels(advanceOnReachable: boolean) {
    if (!normalizedUrl) {
      setFetchStatus({ok: false, status: 'invalid_url', message: '请先填写服务地址'})
      return
    }
    if (!apiKey.trim() && !reusingSavedKey && preset.requiresApiKey !== false) {
      setFetchStatus({ok: false, status: 'missing_key', message: '请先填写 API Key'})
      return
    }
    const requestSeq = ++probeSeqRef.current
    const requestPreset = preset
    setProbingModels(true)
    setFetchStatus(null)
    try {
      const res = await api<ModelListResponse>('/model/models', {
        method: 'POST',
        body: JSON.stringify({
          base_url: normalizedUrl,
          api_key: apiKey.trim() || null,
        }),
      })
      if (!mountedRef.current || probeSeqRef.current !== requestSeq) return
      if (res.ok && res.models.length > 0) {
        setFetchedModels(res.models)
        setFetchStatus({ok: true, status: res.status, message: res.message})
        const ordered = resolveDisplayedModels(res.models, requestPreset.recommendedModels)
        const current = modelName.trim()
        if (!current || !ordered.includes(current)) {
          setModelName(ordered[0] ?? res.models[0]!)
        }
        if (advanceOnReachable) setView('models')
      } else if (res.status === 'unavailable' || res.ok) {
        // Endpoint reachable even if /models is not exposed; let user pick or enter model ID.
        setFetchedModels([])
        setFetchStatus({ok: true, status: res.status, message: res.message})
        if (advanceOnReachable) setView('models')
      } else {
        setFetchedModels([])
        setFetchStatus({ok: false, status: res.status, message: res.message})
      }
    } catch (err) {
      if (!mountedRef.current || probeSeqRef.current !== requestSeq) return
      setFetchedModels([])
      setFetchStatus({
        ok: false,
        status: 'unreachable',
        message: err instanceof Error ? err.message : '无法获取模型列表',
      })
    } finally {
      if (mountedRef.current && probeSeqRef.current === requestSeq) {
        setProbingModels(false)
      }
    }
  }

  async function runConnectionTest(
    override?: {baseUrl: string; model: string; apiKey: string | null},
  ) {
    const targetUrl = override ? normalizeBaseUrl(override.baseUrl) : normalizedUrl
    const targetModel = override ? override.model.trim() : modelName.trim()
    const targetKey = override ? override.apiKey : apiKey.trim() || null
    const fp = override
      ? buildModelFingerprint(targetUrl, targetModel, targetKey || '', true)
      : currentFingerprint

    const requestSeq = ++testSeqRef.current
    setTesting(true)
    try {
      const res = await api<ModelTestResponse>('/model/test', {
        method: 'POST',
        body: JSON.stringify({
          base_url: targetUrl,
          model: targetModel,
          api_key: targetKey,
        }),
      })
      if (!mountedRef.current || testSeqRef.current !== requestSeq) return
      setTestResult(res)
      setTestFingerprint(fp)
    } catch (err) {
      if (!mountedRef.current || testSeqRef.current !== requestSeq) return
      setTestResult({
        ok: false,
        status: 'unreachable',
        message: err instanceof Error ? err.message : '测试连接失败',
        latency_ms: 0,
        http_status: null,
      })
      setTestFingerprint(fp)
    } finally {
      if (mountedRef.current && testSeqRef.current === requestSeq) {
        setTesting(false)
      }
    }
  }

  async function saveModelConfig(overrideExtra?: string) {
    const targetUrl = view === 'home' ? savedUrl : normalizedUrl
    const targetModel = view === 'home' ? (state?.model.model || '').trim() : modelName.trim()
    if (!targetUrl) {
      notify('请填写服务地址', 'danger')
      return
    }
    if (!targetModel) {
      notify('请填写或选择默认模型', 'danger')
      return
    }
    const rawExtra = overrideExtra ?? extraModels
    const assistantList = rawExtra
      .split(/[\n,]+/)
      .map(s => s.trim())
      .filter(Boolean)

    setSaving(true)
    try {
      await api('/model', {
        method: 'PUT',
        body: JSON.stringify({
          base_url: targetUrl,
          model: targetModel,
          api_key: view === 'home' ? null : apiKey.trim() ? apiKey.trim() : null,
          assistant_models: assistantList.length ? assistantList : undefined,
        }),
      })
      setApiKey('')
      setShowKey(false)
      const next = await refresh()
      if (next && !next.model.ready) {
        notify('配置已保存，但还缺少该服务的 API Key', 'danger')
      } else if (next) {
        notify('模型配置已保存并启用', 'success')
        setView('home')
      }
    } catch (err) {
      notify(err instanceof Error ? err.message : '保存模型配置失败', 'danger')
    } finally {
      setSaving(false)
    }
  }

  async function disconnectModel() {
    invalidateModelProbe()
    setDisconnecting(true)
    try {
      await api('/model', {method: 'DELETE'})
      setApiKey('')
      setShowKey(false)
      setExtraModels('')
      setFetchedModels([])
      setFetchStatus(null)
      setTestResult(null)
      setConfirmDisconnect(false)
      await refresh()
      const zhipu = getModelPreset('zhipu')
      setPresetId(zhipu.id)
      setBaseUrl(zhipu.baseUrl)
      setModelName(zhipu.defaultModel)
      setEditingBaseUrl(false)
      setView('pick')
      notify('已断开模型连接并清除本机密钥', 'success')
    } catch (err) {
      notify(err instanceof Error ? err.message : '断开模型连接失败', 'danger')
    } finally {
      setDisconnecting(false)
    }
  }

  function resetToSavedAndGo(target: SetupView) {
    invalidateModelProbe()
    if (state?.model) {
      const initial = detectInitialPreset(state.model)
      const p = getModelPreset(initial.presetId)
      setPresetId(initial.presetId)
      setBaseUrl(initial.baseUrl)
      setModelName(initial.model)
      setEditingBaseUrl(Boolean(p.expandBaseUrlByDefault))
      setApiKey('')
      setShowKey(false)
      setFetchStatus(null)
    }
    setView(target)
  }

  // ── Home Overview (already configured) ────────────────────────────────────
  if (view === 'home' && isConfigured && state?.model) {
    const homeFingerprint = buildModelFingerprint(savedUrl, state.model.model, '', true)
    const homeTestCurrent = Boolean(testResult && testFingerprint === homeFingerprint)

    return (
      <div className="wb-settings-groups">
        <div className="wb-setup-ready-banner" role="status">
          <div className="wb-setup-ready-main">
            <CheckCircle2 size={16} className="wb-setup-ready-icon" aria-hidden="true" />
            <span>
              模型已就绪 · <strong>{savedPreset.label}</strong>
              <span className="wb-setup-ready-sep">/</span>
              <code className="wb-mono-num">{state.model.model}</code>
            </span>
          </div>
          <button
            type="button"
            className="wb-btn wb-btn-secondary wb-btn-sm"
            disabled={testing}
            onClick={() =>
              void runConnectionTest({
                baseUrl: savedUrl,
                model: state.model.model,
                apiKey: null,
              })
            }
          >
            {testing ? (
              <Loader2 size={13} className="wb-spin" aria-hidden="true" />
            ) : (
              <PlugZap size={13} aria-hidden="true" />
            )}
            <span>{testing ? '检测中…' : '测试连接'}</span>
          </button>
        </div>

        {homeTestCurrent && testResult && (
          <div
            className={cn('wb-setup-probe-banner', testResult.ok ? 'is-ok' : 'is-err')}
            role="status"
          >
            {testResult.ok ? (
              <CheckCircle2 size={14} aria-hidden="true" />
            ) : (
              <CircleAlert size={14} aria-hidden="true" />
            )}
            <span>
              {testResult.message}
              {testResult.ok && testResult.latency_ms > 0 ? ` · ${testResult.latency_ms} ms` : ''}
            </span>
          </div>
        )}

        <section className="wb-setting-group" aria-labelledby="model-current-heading">
          <div className="wb-setting-group-head">
            <h2 id="model-current-heading" className="wb-setting-group-title">
              当前连接
            </h2>
          </div>
          <div className="wb-setting-list">
            <div className="wb-setting-row">
              <div className="wb-setting-inline wb-provider-summary">
                <ProviderBadge preset={savedPreset} />
                <div className="wb-setting-label">
                  <span className="wb-setting-label-title">{savedPreset.label}</span>
                  <span className="wb-setting-label-hint wb-mono-num">{savedUrl}</span>
                </div>
              </div>
              <div className="wb-setting-control wb-setting-inline">
                <button
                  type="button"
                  className="wb-btn wb-btn-secondary wb-btn-sm"
                  onClick={() => resetToSavedAndGo('connect')}
                >
                  编辑密钥
                </button>
                <button
                  type="button"
                  className="wb-btn wb-btn-secondary wb-btn-sm"
                  onClick={() => {
                    setProviderQuery('')
                    setView('pick')
                  }}
                >
                  更换服务商
                </button>
              </div>
            </div>

            <div className="wb-setting-row">
              <div className="wb-setting-label">
                <span className="wb-setting-label-title">默认模型</span>
                <span className="wb-setting-label-hint wb-mono-num">{state.model.model}</span>
              </div>
              <div className="wb-setting-control">
                <button
                  type="button"
                  className="wb-btn wb-btn-secondary wb-btn-sm"
                  onClick={() => {
                    resetToSavedAndGo('models')
                    void fetchProviderModels(false)
                  }}
                >
                  切换模型
                </button>
              </div>
            </div>

            <div className="wb-setting-row">
              <div className="wb-setting-label">
                <span className="wb-setting-label-title">断开模型连接</span>
                <span className="wb-setting-label-hint">清除当前账号的模型配置与本机 API Key</span>
              </div>
              <div className="wb-setting-control wb-setting-inline">
                {confirmDisconnect ? (
                  <>
                    <button
                      type="button"
                      className="wb-setting-ghost-btn"
                      disabled={disconnecting}
                      onClick={() => setConfirmDisconnect(false)}
                    >
                      取消
                    </button>
                    <button
                      type="button"
                      className="wb-btn wb-btn-danger wb-btn-sm"
                      disabled={disconnecting}
                      onClick={() => void disconnectModel()}
                    >
                      {disconnecting ? '断开中…' : '确认断开'}
                    </button>
                  </>
                ) : (
                  <button
                    type="button"
                    className="wb-setting-danger-btn"
                    onClick={() => setConfirmDisconnect(true)}
                  >
                    断开连接
                  </button>
                )}
              </div>
            </div>
          </div>
          <p className="wb-setting-footnote">
            使用 AI 线索精修或学习助手时，课堂文本会发送至所选服务商计费；API Key 仅保存在本机。
          </p>
        </section>

        <section className="wb-setting-group" aria-labelledby="model-advanced-heading">
          <div className="wb-setting-group-head">
            <h2 id="model-advanced-heading" className="wb-setting-group-title">
              高级
            </h2>
          </div>
          <div className="wb-setting-list">
            <button
              type="button"
              className="wb-setting-row wb-setting-disclosure"
              aria-expanded={advancedOpen}
              aria-controls="cfg-extra-models-panel"
              onClick={() => setAdvancedOpen(v => !v)}
            >
              <span className="wb-setting-label">
                <span className="wb-setting-label-title">课程问答可选模型</span>
              </span>
              <span className="wb-setting-control wb-setting-inline">
                {extraModelList.length > 0 && (
                  <span className="wb-setting-muted-text wb-mono-num">
                    {extraModelList.length} 项
                  </span>
                )}
                <ChevronRight
                  size={15}
                  className={cn('wb-setting-chevron', advancedOpen && 'is-open')}
                  aria-hidden="true"
                />
              </span>
            </button>

            {advancedOpen && (
              <div id="cfg-extra-models-panel" className="wb-setting-row is-stacked">
                <textarea
                  id="cfg-extra-models"
                  className="wb-setting-textarea"
                  rows={3}
                  value={extraModels}
                  onChange={e => setExtraModels(e.target.value)}
                  placeholder="每行一个，需支持工具调用（Function Calling）的模型 ID"
                  aria-label="课程问答可选模型"
                />
                <div className="wb-setting-inline" style={{justifyContent: 'flex-end'}}>
                  <button
                    type="button"
                    className="wb-btn wb-btn-secondary wb-btn-sm"
                    disabled={saving}
                    onClick={() => void saveModelConfig()}
                  >
                    <Check size={13} aria-hidden="true" />
                    <span>{saving ? '保存中…' : '保存可选模型'}</span>
                  </button>
                </div>
              </div>
            )}
          </div>
        </section>
      </div>
    )
  }

  // ── Guided 3-Step Setup ───────────────────────────────────────────────────
  const activeStep: 1 | 2 | 3 = view === 'pick' ? 1 : view === 'connect' ? 2 : 3

  return (
    <div className="wb-settings-groups">
      <Stepper
        activeStep={activeStep}
        canReturnHome={isConfigured}
        onSelectStep={step => {
          if (step === 1) setView('pick')
          else if (step === 2) setView('connect')
          else setView('models')
        }}
        onReturnHome={() => resetToSavedAndGo('home')}
      />

      {view === 'pick' && (
        <section className="wb-setting-group" aria-labelledby="provider-pick-heading">
          <div className="wb-setting-group-head">
            <h2 id="provider-pick-heading" className="wb-setting-group-title">
              选择模型服务商
            </h2>
          </div>

          <div className="wb-provider-search-wrap">
            <Search size={14} className="wb-provider-search-icon" aria-hidden="true" />
            <input
              type="search"
              className="wb-provider-search"
              value={providerQuery}
              onChange={e => setProviderQuery(e.target.value)}
              placeholder="搜索服务商或模型…"
              aria-label="搜索服务商"
            />
          </div>

          <div className="wb-provider-grid" role="list">
            {filteredProviders.map(item => {
              const isCurrentSaved = isConfigured && savedPresetId === item.id
              return (
                <button
                  key={item.id}
                  type="button"
                  role="listitem"
                  className={cn('wb-provider-tile', isCurrentSaved && 'is-saved')}
                  onClick={() => selectProvider(item.id)}
                >
                  <ProviderBadge preset={item} />
                  <span className="wb-provider-tile-name">
                    <span>{item.label}</span>
                    {isCurrentSaved && <span className="wb-provider-current-tag">当前</span>}
                  </span>
                </button>
              )
            })}
            {filteredProviders.length === 0 && (
              <div className="wb-provider-empty">没有匹配的服务商，可选择「自定义服务商」</div>
            )}
          </div>
        </section>
      )}

      {view === 'connect' && (
        <section className="wb-setting-group" aria-labelledby="provider-connect-heading">
          <div className="wb-setting-group-head">
            <h2 id="provider-connect-heading" className="wb-setting-group-title">
              连接账号与密钥
            </h2>
          </div>

          <div className="wb-setting-list">
            <div className="wb-setting-row">
              <div className="wb-setting-inline wb-provider-summary">
                <ProviderBadge preset={preset} />
                <span className="wb-setting-label-title">{preset.label}</span>
              </div>
              <div className="wb-setting-control wb-setting-inline">
                {preset.keyUrl && (
                  <a
                    className="wb-setting-link"
                    href={preset.keyUrl}
                    target="_blank"
                    rel="noopener noreferrer"
                  >
                    <span>{preset.keyLinkLabel || '获取 API Key'}</span>
                    <ExternalLink size={12} aria-hidden="true" />
                  </a>
                )}
                <button
                  type="button"
                  className="wb-setting-ghost-btn"
                  onClick={() => setView('pick')}
                >
                  更换
                </button>
              </div>
            </div>

            <div className="wb-setting-row">
              <div className="wb-setting-label">
                <label htmlFor="cfg-api-key" className="wb-setting-label-title">
                  API Key
                </label>
                {reusingSavedKey && (
                  <span className="wb-setting-label-hint">已保存当前地址密钥，留空沿用</span>
                )}
              </div>
              <div className="wb-setting-control">
                <div className="wb-setting-secret">
                  <input
                    id="cfg-api-key"
                    className="wb-setting-input"
                    type={showKey ? 'text' : 'password'}
                    value={apiKey}
                    onChange={e => {
                      invalidateModelProbe()
                      setApiKey(e.target.value)
                      setFetchedModels([])
                      setFetchStatus(null)
                    }}
                    placeholder={
                      reusingSavedKey
                        ? '留空沿用已保存密钥'
                        : preset.requiresApiKey === false
                          ? '本地服务可留空'
                          : '粘贴 API Key'
                    }
                    autoComplete="off"
                  />
                  <button
                    type="button"
                    className="wb-setting-eye-btn"
                    aria-label={showKey ? '隐藏 API Key' : '显示 API Key'}
                    aria-pressed={showKey}
                    onClick={() => setShowKey(v => !v)}
                  >
                    {showKey ? <EyeOff size={14} /> : <Eye size={14} />}
                  </button>
                </div>
              </div>
            </div>

            <div className="wb-setting-row">
              <div className="wb-setting-label">
                <label htmlFor="cfg-base-url" className="wb-setting-label-title">
                  服务地址
                </label>
                {!showBaseUrlInput && (
                  <span className="wb-setting-label-hint wb-mono-num">{normalizedUrl}</span>
                )}
              </div>
              <div className="wb-setting-control">
                {!showBaseUrlInput ? (
                  <button
                    type="button"
                    className="wb-setting-ghost-btn"
                    onClick={() => setEditingBaseUrl(true)}
                  >
                    修改地址
                  </button>
                ) : (
                  <div className="wb-setting-inline wb-setting-url-control">
                    <input
                      id="cfg-base-url"
                      className="wb-setting-input"
                      type="url"
                      value={baseUrl}
                      onChange={e => handleBaseUrlChange(e.target.value)}
                      placeholder="https://api.example.com/v1"
                      required
                    />
                    {!preset.expandBaseUrlByDefault && (
                      <button
                        type="button"
                        className="wb-setting-ghost-btn"
                        onClick={() => {
                          invalidateModelProbe()
                          setBaseUrl(preset.baseUrl)
                          setEditingBaseUrl(false)
                          setFetchedModels([])
                          setFetchStatus(null)
                        }}
                      >
                        恢复
                      </button>
                    )}
                  </div>
                )}
              </div>
            </div>

            {fetchStatus && !fetchStatus.ok && (
              <div className="wb-setting-row is-stacked" role="alert">
                <div className="wb-setup-probe-banner is-err">
                  <CircleAlert size={14} aria-hidden="true" />
                  <span>{fetchStatus.message}</span>
                </div>
              </div>
            )}

            <div className="wb-setting-row wb-setting-row-actions">
              <button
                type="button"
                className="wb-setting-ghost-btn"
                onClick={() => setView('pick')}
              >
                <ArrowLeft size={13} aria-hidden="true" />
                <span>上一步</span>
              </button>

              <div className="wb-setting-inline">
                <button
                  type="button"
                  className="wb-btn wb-btn-secondary wb-btn-sm"
                  disabled={probingModels || !normalizedUrl}
                  onClick={() => setView('models')}
                >
                  跳过检测
                </button>
                <button
                  type="button"
                  className="wb-btn wb-btn-primary wb-btn-sm"
                  disabled={probingModels}
                  onClick={() => void fetchProviderModels(true)}
                >
                  {probingModels ? (
                    <Loader2 size={13} className="wb-spin" aria-hidden="true" />
                  ) : null}
                  <span>{probingModels ? '验证中…' : '验证并继续'}</span>
                  {!probingModels && <ArrowRight size={13} aria-hidden="true" />}
                </button>
              </div>
            </div>
          </div>
          <p className="wb-setting-footnote">
            API Key 仅保存在本机私有文件中；课堂文本仅在调用学习助手或线索精修时发送至所选服务商。
          </p>
        </section>
      )}

      {view === 'models' && (
        <form
          className="wb-settings-groups"
          onSubmit={e => {
            e.preventDefault()
            void saveModelConfig()
          }}
        >
          <section className="wb-setting-group" aria-labelledby="provider-models-heading">
            <div className="wb-setting-group-head">
              <h2 id="provider-models-heading" className="wb-setting-group-title">
                选择默认模型
              </h2>
              <button
                type="button"
                className="wb-setting-ghost-btn"
                disabled={probingModels || !normalizedUrl}
                onClick={() => void fetchProviderModels(false)}
              >
                <RefreshCw
                  size={12}
                  className={probingModels ? 'wb-spin' : undefined}
                  aria-hidden="true"
                />
                <span>{probingModels ? '拉取中…' : '刷新模型列表'}</span>
              </button>
            </div>

            <div className="wb-setting-list">
              <div className="wb-setting-row">
                <div className="wb-setting-label">
                  <label htmlFor="cfg-model" className="wb-setting-label-title">
                    默认模型 ID
                  </label>
                  <span className="wb-setting-label-hint">
                    {preset.label}
                    {fetchStatus?.message ? ` · ${fetchStatus.message}` : ''}
                  </span>
                </div>
                <div className="wb-setting-control">
                  <input
                    id="cfg-model"
                    className="wb-setting-input wb-mono-num"
                    type="text"
                    value={modelName}
                    onChange={e => setModelName(e.target.value)}
                    placeholder="从下方选择或直接输入模型 ID"
                    required
                  />
                </div>
              </div>

              {allModelCandidates.length > 0 && (
                <div className="wb-setting-row is-stacked">
                  {allModelCandidates.length > 6 && (
                    <div className="wb-provider-search-wrap is-compact">
                      <Search size={13} className="wb-provider-search-icon" aria-hidden="true" />
                      <input
                        type="search"
                        className="wb-provider-search is-compact"
                        value={modelQuery}
                        onChange={e => setModelQuery(e.target.value)}
                        placeholder={`筛选 ${allModelCandidates.length} 个模型…`}
                        aria-label="筛选模型列表"
                      />
                    </div>
                  )}

                  <div className="wb-model-picker-list" role="listbox" aria-label="可选模型">
                    {filteredModels.map(id => {
                      const selected = modelName.trim() === id
                      const isRecommended = preset.recommendedModels.includes(id)
                      return (
                        <button
                          key={id}
                          type="button"
                          role="option"
                          aria-selected={selected}
                          className={cn('wb-model-option-row', selected && 'is-selected')}
                          onClick={() => setModelName(id)}
                        >
                          <span className="wb-model-option-main">
                            <code className="wb-mono-num">{id}</code>
                            {isRecommended && (
                              <span className="wb-model-rec-tag">推荐</span>
                            )}
                          </span>
                          {selected && <Check size={14} className="wb-model-option-check" aria-hidden="true" />}
                        </button>
                      )
                    })}
                    {filteredModels.length === 0 && (
                      <div className="wb-provider-empty">没有匹配项，可在上方输入框直接手填</div>
                    )}
                  </div>
                </div>
              )}

              {testIsCurrent && testResult && (
                <div className="wb-setting-row is-stacked" role="status">
                  <div
                    className={cn(
                      'wb-setup-probe-banner',
                      testResult.ok ? 'is-ok' : 'is-err',
                    )}
                  >
                    {testResult.ok ? (
                      <CheckCircle2 size={14} aria-hidden="true" />
                    ) : (
                      <CircleAlert size={14} aria-hidden="true" />
                    )}
                    <span>
                      {testResult.message}
                      {testResult.ok && testResult.latency_ms > 0
                        ? ` · ${testResult.latency_ms} ms`
                        : ''}
                    </span>
                  </div>
                </div>
              )}

              <div className="wb-setting-row wb-setting-row-actions">
                <button
                  type="button"
                  className="wb-setting-ghost-btn"
                  onClick={() => setView('connect')}
                >
                  <ArrowLeft size={13} aria-hidden="true" />
                  <span>上一步</span>
                </button>

                <div className="wb-setting-inline">
                  <button
                    type="button"
                    className="wb-btn wb-btn-secondary wb-btn-sm"
                    disabled={testing || !modelName.trim()}
                    onClick={() => void runConnectionTest()}
                  >
                    {testing ? (
                      <Loader2 size={13} className="wb-spin" aria-hidden="true" />
                    ) : (
                      <PlugZap size={13} aria-hidden="true" />
                    )}
                    <span>{testing ? '测试中…' : '测试连接'}</span>
                  </button>
                  <button
                    type="submit"
                    className="wb-btn wb-btn-primary wb-btn-sm"
                    disabled={saving || !modelName.trim()}
                  >
                    <Check size={13} aria-hidden="true" />
                    <span>{saving ? '保存中…' : '保存并启用'}</span>
                  </button>
                </div>
              </div>
            </div>
          </section>

          <section className="wb-setting-group" aria-labelledby="model-advanced-step-heading">
            <div className="wb-setting-group-head">
              <h2 id="model-advanced-step-heading" className="wb-setting-group-title">
                高级
              </h2>
            </div>
            <div className="wb-setting-list">
              <button
                type="button"
                className="wb-setting-row wb-setting-disclosure"
                aria-expanded={advancedOpen}
                aria-controls="cfg-extra-models-panel"
                onClick={() => setAdvancedOpen(v => !v)}
              >
                <span className="wb-setting-label">
                  <span className="wb-setting-label-title">课程问答可选模型</span>
                </span>
                <span className="wb-setting-control wb-setting-inline">
                  {extraModelList.length > 0 && (
                    <span className="wb-setting-muted-text wb-mono-num">
                      {extraModelList.length} 项
                    </span>
                  )}
                  <ChevronRight
                    size={15}
                    className={cn('wb-setting-chevron', advancedOpen && 'is-open')}
                    aria-hidden="true"
                  />
                </span>
              </button>

              {advancedOpen && (
                <div id="cfg-extra-models-panel" className="wb-setting-row is-stacked">
                  <textarea
                    id="cfg-extra-models"
                    className="wb-setting-textarea"
                    rows={3}
                    value={extraModels}
                    onChange={e => setExtraModels(e.target.value)}
                    placeholder="每行一个，需支持工具调用（Function Calling）的模型 ID"
                    aria-label="课程问答可选模型"
                  />
                </div>
              )}
            </div>
          </section>
        </form>
      )}
    </div>
  )
}
