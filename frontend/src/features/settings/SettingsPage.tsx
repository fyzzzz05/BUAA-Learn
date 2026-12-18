import {useCallback, useEffect, useState} from 'react'
import {AlertTriangle, Bell, Bug, Check, Copy, Download, ExternalLink, FileText, FolderOpen, RefreshCw} from 'lucide-react'
import {api} from '@/app/api'
import {useApp} from '@/app/store'
import type {AppInfo, AppUpdate, DailyPreferences, NotificationCategories} from '@/app/types'
import {Switch} from '@/shared/ui/switch'
import {PageHeader, SkeletonBlock, StatusBadge} from '@/shared/ui/workbench'

const DEFAULT_PREFS: DailyPreferences = {
  enabled: true,
  categories: {
    daily_digest: true,
    materials_ready: true,
    important_clues: true,
    confirmed_deadlines: true,
    login_expired: true,
  },
  quiet_hours: {
    enabled: true,
    start: '23:00',
    end: '07:30',
  },
  desktop_background_resident: false,
  desktop_autostart: false,
}

const NOTIF_CATEGORY_LABELS: [keyof NotificationCategories, string][] = [
  ['daily_digest', '每日汇总'],
  ['materials_ready', '新材料与智学摘要就绪'],
  ['important_clues', '待核对课堂线索'],
  ['confirmed_deadlines', '已确认临期作业'],
  ['login_expired', '登录状态失效'],
]

interface DesktopUpdateState {
  version: string
  supported: boolean
  manualInstall: boolean
  status: 'idle' | 'checking' | 'current' | 'available' | 'downloading' | 'ready' | 'installing'
  update: {version: string; notes: string; size: number} | null
  error: string
  percent: number
}

interface DesktopBridge {
  settings(): Promise<DesktopUpdateState>
  checkUpdate(): Promise<DesktopUpdateState>
  downloadUpdate(): Promise<DesktopUpdateState>
  cancelUpdate(): Promise<void>
  installUpdate(): Promise<DesktopUpdateState>
  openData(): Promise<boolean>
  openLog(): Promise<boolean>
  onUpdate(callback: (value: DesktopUpdateState) => void): () => void
}

function DesktopPanel({desktop}: {desktop: DesktopBridge}) {
  const [updateState, setUpdateState] = useState<DesktopUpdateState | null>(null)
  const [err, setErr] = useState('')
  const [diagErr, setDiagErr] = useState('')
  const [opening, setOpening] = useState<'data' | 'log' | null>(null)

  useEffect(() => {
    let active = true
    const off = desktop.onUpdate(setUpdateState)
    void desktop
      .settings()
      .then(v => {
        if (active) setUpdateState(cur => cur ?? v)
      })
      .catch(() => {
        if (active) setErr('无法读取桌面版本信息。')
      })
    return () => {
      active = false
      off()
    }
  }, [desktop])

  async function runAction(action: 'checkUpdate' | 'downloadUpdate' | 'cancelUpdate' | 'installUpdate') {
    setErr('')
    try {
      await desktop[action]()
    } catch {
      setErr('更新操作未完成，请重试。')
    }
  }

  async function openFolder(which: 'data' | 'log') {
    setDiagErr('')
    setOpening(which)
    try {
      const ok = await (which === 'data' ? desktop.openData() : desktop.openLog())
      if (!ok) throw new Error('failed')
    } catch {
      setDiagErr(which === 'data' ? '无法打开数据目录。' : '无法打开诊断日志。')
    } finally {
      setOpening(null)
    }
  }

  const status = updateState?.status
  const busy = status === 'checking' || status === 'downloading' || status === 'installing'

  return (
    <div id="desktop-settings" className="wb-settings-stack">
      <section className="wb-settings-card" aria-labelledby="desktop-updates-heading">
        <div className="wb-settings-card-head">
          <h2 id="desktop-updates-heading">桌面端更新</h2>
          {updateState && <StatusBadge tone="neutral">v{updateState.version}</StatusBadge>}
        </div>
        <div className="wb-settings-card-body">
          <div className="wb-inline-actions">
            <button
              type="button"
              className="wb-btn wb-btn-secondary"
              disabled={!updateState?.supported || busy}
              onClick={() => void runAction('checkUpdate')}
            >
              <RefreshCw size={14} className={status === 'checking' ? 'wb-spin' : undefined} aria-hidden="true" />
              <span>检查更新</span>
            </button>
            <span className="wb-muted-text" role="status">
              {status === 'checking'
                ? '正在检查更新…'
                : status === 'current'
                  ? '已是当前平台的最新版本'
                  : updateState && !updateState.supported
                    ? '此构建不支持应用内更新'
                    : ''}
            </span>
          </div>

          {updateState?.update && status !== 'checking' && (
            <div className="wb-release-box">
              <strong>发现新版本 {updateState.update.version}</strong>
              {updateState.update.notes && <pre>{updateState.update.notes}</pre>}
              {status === 'downloading' && (
                <div className="wb-inline-actions">
                  <div className="wb-progress-bar flex-1">
                    <span style={{width: `${updateState.percent}%`}} />
                  </div>
                  <span className="wb-mono-num">{updateState.percent}%</span>
                  <button
                    type="button"
                    className="wb-btn wb-btn-ghost wb-btn-sm"
                    onClick={() => void runAction('cancelUpdate')}
                  >
                    取消
                  </button>
                </div>
              )}
              {status === 'available' && (
                <button
                  type="button"
                  className="wb-btn wb-btn-primary"
                  onClick={() => void runAction('downloadUpdate')}
                >
                  <Download size={14} aria-hidden="true" />
                  <span>下载安装包</span>
                </button>
              )}
              {(status === 'ready' || status === 'installing') && (
                <button
                  type="button"
                  className="wb-btn wb-btn-primary"
                  disabled={status === 'installing'}
                  onClick={() => void runAction('installUpdate')}
                >
                  {updateState.manualInstall ? '退出并打开安装包' : '退出并安装'}
                </button>
              )}
            </div>
          )}

          {(err || updateState?.error) && (
            <div className="wb-alert wb-alert-danger">{err || updateState?.error}</div>
          )}
        </div>
      </section>

      <section className="wb-settings-card" aria-labelledby="desktop-diag-heading">
        <div className="wb-settings-card-head">
          <h2 id="desktop-diag-heading">本地数据与诊断</h2>
        </div>
        <div className="wb-settings-card-body">
          <div className="wb-inline-actions">
            <button
              type="button"
              className="wb-btn wb-btn-secondary"
              disabled={opening !== null}
              onClick={() => void openFolder('data')}
            >
              <FolderOpen size={14} aria-hidden="true" />
              <span>打开数据目录</span>
            </button>
            <button
              type="button"
              className="wb-btn wb-btn-secondary"
              disabled={opening !== null}
              onClick={() => void openFolder('log')}
            >
              <FileText size={14} aria-hidden="true" />
              <span>打开诊断日志</span>
            </button>
          </div>
          {diagErr && <div className="wb-alert wb-alert-danger">{diagErr}</div>}
        </div>
      </section>
    </div>
  )
}

async function loadAppInfo() {
  const info = await api<AppInfo>('/app/info').catch(() => null)
  return info?.runtime === 'tauri' ? info : null
}

function updateSummary(notes: string) {
  const lines = notes.split(/\r?\n/).filter(line => /^[-*] /.test(line))
  if (!lines.length) return notes.trim()
  return lines.slice(0, 3).map(line => line.replace(/^[-*] /, '• ').replace(/\*\*|`/g, '')).join('\n')
}

function TauriPanel({info}: {info: AppInfo}) {
  const [update, setUpdate] = useState<AppUpdate | null>(null)
  const [checking, setChecking] = useState(false)
  const [checkError, setCheckError] = useState('')
  const [opening, setOpening] = useState(false)
  const [openError, setOpenError] = useState('')

  async function checkUpdate() {
    setChecking(true)
    setCheckError('')
    setUpdate(null)
    try {
      setUpdate(await api<AppUpdate>('/app/check-update', {method: 'POST'}))
    } catch (error) {
      setCheckError(error instanceof Error ? error.message : '检查更新失败，请稍后重试。')
    } finally {
      setChecking(false)
    }
  }

  async function openData() {
    setOpening(true)
    setOpenError('')
    try {
      const result = await api<{ok: boolean; message?: string}>('/app/open-data-dir', {method: 'POST'})
      if (!result.ok) setOpenError(result.message || '无法打开数据目录。')
    } catch (error) {
      setOpenError(error instanceof Error ? error.message : '无法打开数据目录。')
    } finally {
      setOpening(false)
    }
  }

  return (
    <div id="desktop-settings" className="wb-settings-stack">
      <section className="wb-settings-card" aria-labelledby="app-updates-heading">
        <div className="wb-settings-card-head">
          <h2 id="app-updates-heading">应用版本与更新</h2>
          <StatusBadge tone="neutral">v{info.version}</StatusBadge>
        </div>
        <div className="wb-settings-card-body" aria-live="polite">
          <div className="wb-inline-actions">
            <button type="button" className="wb-btn wb-btn-secondary" disabled={checking} onClick={checkUpdate}>
              <RefreshCw size={14} className={checking ? 'wb-spin' : undefined} aria-hidden="true" />
              {checking ? '正在检查…' : '检查更新'}
            </button>
            {update && !update.update_available && (
              <span>{update.latest_version ? '已是最新版本' : '暂无正式版本'}</span>
            )}
          </div>
          {checkError && <div className="wb-alert wb-alert-danger">{checkError}</div>}
          {update?.update_available && (
            <div className="wb-release-box">
              <strong>发现新版本 v{update.latest_version}</strong>
              {update.notes && <pre>{updateSummary(update.notes)}</pre>}
              <div className="wb-inline-actions">
                {update.download_url && (
                  <a className="wb-btn wb-btn-primary" href={update.download_url} title={update.asset_name ?? undefined}>
                    <Download size={14} aria-hidden="true" />下载安装包
                  </a>
                )}
                <a className="wb-btn wb-btn-secondary" href={update.release_url}>
                  <ExternalLink size={14} aria-hidden="true" />查看发布页
                </a>
              </div>
            </div>
          )}
        </div>
      </section>
      {info.can_open_data_dir && (
        <section className="wb-settings-card" aria-labelledby="local-data-heading">
          <div className="wb-settings-card-head">
            <h2 id="local-data-heading">本地数据</h2>
            <button type="button" className="wb-btn wb-btn-secondary" disabled={opening} onClick={openData}>
              <FolderOpen size={14} aria-hidden="true" />打开数据目录
            </button>
          </div>
          {openError && <div role="alert" className="wb-alert wb-alert-danger">{openError}</div>}
        </section>
      )}
    </div>
  )
}

export function SettingsPage() {
  const {state, loading, refresh, notify} = useApp()
  const [baseUrl, setBaseUrl] = useState('')
  const [modelName, setModelName] = useState('')
  const [apiKey, setApiKey] = useState('')
  const [extraModels, setExtraModels] = useState('')
  const [saving, setSaving] = useState(false)
  const [initialized, setInitialized] = useState(false)
  const [copiedDiag, setCopiedDiag] = useState(false)
  const [prefs, setPrefs] = useState<DailyPreferences>(DEFAULT_PREFS)
  const [savingPrefs, setSavingPrefs] = useState(false)

  useEffect(() => {
    void api<DailyPreferences>('/notifications/settings')
      .then(res => setPrefs(res))
      .catch(() => undefined)
  }, [])

  const updatePrefs = useCallback(
    async (next: DailyPreferences) => {
      setPrefs(next)
      setSavingPrefs(true)
      try {
        const saved = await api<DailyPreferences>('/notifications/settings', {
          method: 'PUT',
          body: JSON.stringify(next),
        })
        setPrefs(saved)
      } catch (err) {
        notify(err instanceof Error ? err.message : '保存通知设置失败', 'danger')
      } finally {
        setSavingPrefs(false)
      }
    },
    [notify],
  )

  useEffect(() => {
    if (state?.model && !initialized) {
      setBaseUrl(state.model.base_url || '')
      setModelName(state.model.model || '')
      setExtraModels((state.model.assistant_models || []).join('\n'))
      setInitialized(true)
    }
  }, [state?.model, initialized])

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault()
    if (!modelName.trim()) {
      notify('请填写模型名称', 'danger')
      return
    }
    setSaving(true)
    try {
      const assistantList = extraModels
        .split(/[\n,]+/)
        .map(s => s.trim())
        .filter(Boolean)

      await api('/model', {
        method: 'PUT',
        body: JSON.stringify({
          base_url: baseUrl.trim(),
          model: modelName.trim(),
          api_key: apiKey.trim() ? apiKey.trim() : null,
          assistant_models: assistantList.length ? assistantList : undefined,
        }),
      })
      setApiKey('')
      await refresh()
      notify('模型配置已保存', 'success')
    } catch (err) {
      notify(err instanceof Error ? err.message : '保存模型配置失败', 'danger')
    } finally {
      setSaving(false)
    }
  }

  const desktop = (window as unknown as {buaaDesktop?: DesktopBridge}).buaaDesktop

  const [appInfo, setAppInfo] = useState<AppInfo | null>(null)
  useEffect(() => {
    if (desktop) return
    let active = true
    void loadAppInfo().then(info => {
      if (active) setAppInfo(info)
    })
    return () => { active = false }
  }, [desktop])

  async function copyDiagnostics() {
    const coursesCount = state?.courses.length ?? 0
    const automationsOn = (state?.automations ?? []).filter(a => a.enabled).length
    const info = desktop ? null : appInfo ?? await loadAppInfo()
    const runtime = desktop
      ? `Desktop v${await desktop.settings().then(s => s.version).catch(() => 'unknown')}`
      : info ? `Tauri v${info.version}` : 'Web / Source'
    const lines = [
      'BUAA Learn Diagnostics (Sanitized)',
      `- Runtime: ${runtime}`,
      `- Platform: ${info ? `${info.platform} ${info.arch}` : navigator.platform || 'unknown'}`,
      `- Semester: ${state?.semester?.id || 'unset'}`,
      `- Courses: ${coursesCount} (Automations enabled: ${automationsOn})`,
      `- Model configured: ${state?.model.ready ? 'yes' : 'no'} (${state?.model.model || 'none'})`,
      `- Logged in: ${state?.auth?.logged_in ? 'yes' : 'no'}`,
    ].join('\n')
    try {
      await navigator.clipboard.writeText(lines)
      setCopiedDiag(true)
      notify('已复制脱敏诊断信息（不含 API Key 与个人学号）', 'success')
      window.setTimeout(() => setCopiedDiag(false), 1800)
    } catch {
      notify('复制失败，请检查剪贴板权限', 'danger')
    }
  }

  if (loading && !state) {
    return (
      <div className="wb-page">
        <SkeletonBlock className="h-8 w-40 mb-6" />
        <SkeletonBlock className="h-72 w-full max-w-2xl" />
      </div>
    )
  }

  return (
    <div className="wb-page wb-settings-page">
      <PageHeader
        title="模型与设置"
        meta={
          state?.model.ready ? (
            <StatusBadge tone="green">模型已就绪</StatusBadge>
          ) : (
            <StatusBadge tone="amber">未配置模型</StatusBadge>
          )
        }
      />

      <div className="wb-settings-stack">
        <section className="wb-settings-card" aria-labelledby="model-config-heading">
          <div className="wb-settings-card-head">
            <h2 id="model-config-heading">学习模型服务</h2>
            {state?.model.has_key && <StatusBadge tone="blue">已保存 API Key</StatusBadge>}
          </div>

          <form className="wb-settings-form" onSubmit={e => void handleSubmit(e)}>
            <div className="wb-field">
              <label htmlFor="cfg-base-url">服务地址（Base URL）</label>
              <input
                id="cfg-base-url"
                type="url"
                value={baseUrl}
                onChange={e => setBaseUrl(e.target.value)}
                placeholder="https://api.deepseek.com/v1"
                required
              />
            </div>

            <div className="wb-field">
              <label htmlFor="cfg-model">默认模型名称</label>
              <input
                id="cfg-model"
                type="text"
                value={modelName}
                onChange={e => setModelName(e.target.value)}
                placeholder="deepseek-chat"
                required
              />
            </div>

            <div className="wb-field">
              <label htmlFor="cfg-api-key">API Key</label>
              <input
                id="cfg-api-key"
                type="password"
                value={apiKey}
                onChange={e => setApiKey(e.target.value)}
                placeholder={state?.model.has_key ? '留空则沿用已保存的密钥' : 'sk-...（本地无鉴权服务可留空）'}
                autoComplete="off"
              />
            </div>

            <div className="wb-field">
              <label htmlFor="cfg-extra-models">课程问答可选模型（可选，每行一个）</label>
              <textarea
                id="cfg-extra-models"
                rows={3}
                value={extraModels}
                onChange={e => setExtraModels(e.target.value)}
                placeholder="需要支持工具调用（Function Calling）的模型 ID"
              />
            </div>

            <div className="wb-alert wb-alert-amber">
              <AlertTriangle size={15} aria-hidden="true" />
              <span>生成笔记或提问时，课堂文本会发送到上述模型服务，调用费用由对应服务商计费；API Key 仅保存在本机。</span>
            </div>

            <div className="wb-form-actions">
              <button type="submit" className="wb-btn wb-btn-primary" disabled={saving}>
                <Check size={14} aria-hidden="true" />
                <span>{saving ? '保存中…' : '保存模型配置'}</span>
              </button>
            </div>
          </form>
        </section>

        <section className="wb-settings-card" aria-labelledby="daily-notif-heading">
          <div className="wb-settings-card-head">
            <h2 id="daily-notif-heading">通知与后台更新</h2>
            <StatusBadge tone={prefs.enabled ? 'green' : 'neutral'}>
              {prefs.enabled ? '已开启' : '已关闭系统提醒'}
            </StatusBadge>
          </div>
          <div className="wb-settings-card-body">
            <div className="wb-pref-row">
              <div className="wb-pref-info">
                <strong>接收课堂更新提醒</strong>
                <small>关闭后仍可在「今日」首页查看合并后的更新列表</small>
              </div>
              <Switch
                checked={prefs.enabled}
                disabled={savingPrefs}
                onCheckedChange={v => void updatePrefs({...prefs, enabled: Boolean(v)})}
                aria-label="接收课堂更新提醒"
              />
            </div>

            {prefs.enabled && (
              <div className="wb-pref-grid">
                {NOTIF_CATEGORY_LABELS.map(([key, label]) => (
                  <div key={key} className="wb-pref-row is-compact">
                    <span>{label}</span>
                    <Switch
                      checked={prefs.categories[key]}
                      disabled={savingPrefs}
                      onCheckedChange={v =>
                        void updatePrefs({
                          ...prefs,
                          categories: {...prefs.categories, [key]: Boolean(v)},
                        })
                      }
                      aria-label={label}
                    />
                  </div>
                ))}
              </div>
            )}

            <div className="wb-pref-row">
              <div className="wb-pref-info">
                <strong>免打扰时段</strong>
                <small>免打扰期间不弹系统通知，仅静默汇总</small>
              </div>
              <div className="wb-pref-quiet-controls">
                <input
                  type="time"
                  className="wb-search-date-input wb-pref-time-input"
                  value={prefs.quiet_hours.start}
                  disabled={!prefs.quiet_hours.enabled || savingPrefs}
                  onChange={e =>
                    void updatePrefs({
                      ...prefs,
                      quiet_hours: {...prefs.quiet_hours, start: e.target.value},
                    })
                  }
                  aria-label="免打扰开始时间"
                />
                <span>–</span>
                <input
                  type="time"
                  className="wb-search-date-input wb-pref-time-input"
                  value={prefs.quiet_hours.end}
                  disabled={!prefs.quiet_hours.enabled || savingPrefs}
                  onChange={e =>
                    void updatePrefs({
                      ...prefs,
                      quiet_hours: {...prefs.quiet_hours, end: e.target.value},
                    })
                  }
                  aria-label="免打扰结束时间"
                />
                <Switch
                  checked={prefs.quiet_hours.enabled}
                  disabled={savingPrefs}
                  onCheckedChange={v =>
                    void updatePrefs({
                      ...prefs,
                      quiet_hours: {...prefs.quiet_hours, enabled: Boolean(v)},
                    })
                  }
                  aria-label="开启免打扰时段"
                />
              </div>
            </div>

            <div className="wb-pref-row">
              <div className="wb-pref-info">
                <strong>桌面端关闭窗口时保持后台驻留</strong>
                <small>关闭主窗口后继续定时拉取已关注课程；关闭此项则关闭窗口直接退出</small>
              </div>
              <Switch
                checked={prefs.desktop_background_resident}
                disabled={savingPrefs}
                onCheckedChange={v =>
                  void updatePrefs({...prefs, desktop_background_resident: Boolean(v)})
                }
                aria-label="桌面端后台驻留"
              />
            </div>

            <div className="wb-pref-row">
              <div className="wb-pref-info">
                <strong>开机自动启动（桌面端）</strong>
              </div>
              <Switch
                checked={prefs.desktop_autostart}
                disabled={savingPrefs}
                onCheckedChange={v =>
                  void updatePrefs({...prefs, desktop_autostart: Boolean(v)})
                }
                aria-label="开机自动启动"
              />
            </div>
          </div>
        </section>

        {desktop ? <DesktopPanel desktop={desktop} /> : appInfo && <TauriPanel info={appInfo} />}

        <section className="wb-settings-card" aria-labelledby="about-oss-heading">
          <div className="wb-settings-card-head">
            <h2 id="about-oss-heading">开源项目与反馈</h2>
            <StatusBadge tone="neutral">MIT License</StatusBadge>
          </div>
          <div className="wb-settings-card-body">
            <div className="wb-inline-actions" style={{justifyContent: 'space-between'}}>
              <div className="wb-inline-actions">
                <button
                  type="button"
                  className="wb-btn wb-btn-secondary"
                  onClick={() => void copyDiagnostics()}
                >
                  {copiedDiag ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
                  <span>{copiedDiag ? '已复制诊断信息' : '复制脱敏诊断信息'}</span>
                </button>
                <a
                  className="wb-btn wb-btn-secondary"
                  href="https://github.com/fyzzzz05/BUAA-Learn/issues/new/choose"
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  <Bug size={14} aria-hidden="true" />
                  <span>反馈问题 / 提建议</span>
                </a>
              </div>
              <div className="wb-inline-actions">
                <a
                  className="wb-btn wb-btn-ghost wb-btn-sm"
                  href="https://fyzzzz05.github.io/BUAA-Learn/"
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  <span>项目主页</span>
                  <ExternalLink size={12} aria-hidden="true" />
                </a>
                <a
                  className="wb-btn wb-btn-ghost wb-btn-sm"
                  href="https://github.com/fyzzzz05/BUAA-Learn"
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  <span>GitHub</span>
                  <ExternalLink size={12} aria-hidden="true" />
                </a>
                <a
                  className="wb-btn wb-btn-ghost wb-btn-sm"
                  href="https://github.com/fyzzzz05/BUAA-Learn/blob/main/CHANGELOG.md"
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  <span>更新日志</span>
                  <ExternalLink size={12} aria-hidden="true" />
                </a>
              </div>
            </div>
          </div>
        </section>
      </div>
    </div>
  )
}
