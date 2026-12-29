import {useCallback, useEffect, useRef, useState} from 'react'
import {AlertTriangle, Bell, Bug, Check, Copy, Download, ExternalLink, FolderOpen, RefreshCw} from 'lucide-react'
import {api} from '@/app/api'
import {useApp} from '@/app/store'
import type {AppInfo, AppUpdateDownloadState, DailyPreferences, NotificationCategories} from '@/app/types'
import {Switch} from '@/shared/ui/switch'
import {PageHeader, SkeletonBlock, StatusBadge} from '@/shared/ui/workbench'
import {buildCliStatusCommand, buildMcpClientConfig} from './mcpConfig'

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

function updateSummary(notes: string) {
  const lines = notes.split(/\r?\n/).filter(line => /^[-*] /.test(line))
  if (!lines.length) return notes.trim()
  return lines.slice(0, 5).map(line => line.replace(/^[-*] /, '• ').replace(/\*\*|`/g, '')).join('\n')
}

function formatBytes(bytes?: number | null) {
  if (!bytes || bytes <= 0) return ''
  const mb = bytes / (1024 * 1024)
  return mb >= 1 ? `${mb.toFixed(1)} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`
}

function CopyButton({label, text}: {label: string; text: string}) {
  const {notify} = useApp()
  const [copied, setCopied] = useState(false)
  const timer = useRef<number | undefined>(undefined)
  useEffect(() => () => window.clearTimeout(timer.current), [])

  async function copy() {
    try {
      await navigator.clipboard.writeText(text)
      window.clearTimeout(timer.current)
      setCopied(true)
      timer.current = window.setTimeout(() => setCopied(false), 2000)
      notify(`已复制 ${label}`, 'success')
    } catch {
      notify('复制失败，请检查剪贴板权限', 'danger')
    }
  }

  return (
    <button type="button" className="wb-btn wb-btn-secondary" onClick={copy}>
      {copied ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
      {copied ? '已复制' : '复制'} {label}
    </button>
  )
}

function TauriPanel({info}: {info: AppInfo}) {
  const {appUpdate, checkAppUpdate, notify} = useApp()
  const [checking, setChecking] = useState(false)
  const [checkedManually, setCheckedManually] = useState(false)
  const [checkError, setCheckError] = useState('')
  const [opening, setOpening] = useState(false)
  const [openError, setOpenError] = useState('')
  const [downloadState, setDownloadState] = useState<AppUpdateDownloadState | null>(
    appUpdate?.download_state ?? null,
  )
  const [installing, setInstalling] = useState(false)
  const [installHint, setInstallHint] = useState('')

  useEffect(() => {
    if (appUpdate?.download_state) {
      setDownloadState(appUpdate.download_state)
    }
  }, [appUpdate?.download_state])

  useEffect(() => {
    if (!appUpdate?.update_available) return
    let active = true
    void api<AppUpdateDownloadState>('/app/update/status')
      .then(st => {
        if (active) setDownloadState(st)
      })
      .catch(() => undefined)
    return () => {
      active = false
    }
  }, [appUpdate?.update_available, appUpdate?.latest_version])

  const downloading = downloadState?.status === 'downloading' || downloadState?.status === 'verifying'

  useEffect(() => {
    if (!downloading) return
    const timer = window.setInterval(async () => {
      try {
        const st = await api<AppUpdateDownloadState>('/app/update/status')
        setDownloadState(st)
      } catch {
        // Ignore transient poll errors.
      }
    }, 400)
    return () => window.clearInterval(timer)
  }, [downloading])

  async function checkUpdate() {
    setChecking(true)
    setCheckError('')
    setInstallHint('')
    try {
      const res = await checkAppUpdate()
      if (res.download_state) setDownloadState(res.download_state)
      setCheckedManually(true)
    } catch (error) {
      setCheckError(error instanceof Error ? error.message : '检查更新失败，请稍后重试。')
    } finally {
      setChecking(false)
    }
  }

  async function startInAppDownload() {
    setCheckError('')
    setInstallHint('')
    try {
      const st = await api<AppUpdateDownloadState>('/app/update/download', {method: 'POST'})
      setDownloadState(st)
    } catch (error) {
      setCheckError(error instanceof Error ? error.message : '无法开始下载更新，请改用浏览器下载。')
    }
  }

  async function cancelInAppDownload() {
    try {
      const st = await api<AppUpdateDownloadState>('/app/update/cancel', {method: 'POST'})
      setDownloadState(st)
    } catch {
      // Ignore cancel error.
    }
  }

  async function launchInstall() {
    setInstalling(true)
    setCheckError('')
    try {
      const res = await api<{ok: boolean; install_mode: string}>('/app/update/install', {method: 'POST'})
      if (res.install_mode === 'dmg') {
        setInstallHint('已打开安装包，将 BUAA Learn 拖入「应用程序」覆盖即可，本地数据与登录态会自动保留。')
      } else {
        setInstallHint('正在启动安装向导并退出当前版本，安装完成后本地数据与登录态会自动保留。')
      }
      notify('已启动更新安装程序', 'success')
    } catch (error) {
      setCheckError(error instanceof Error ? error.message : '无法启动安装程序，请尝试在浏览器下载。')
    } finally {
      setInstalling(false)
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

  const installMode = appUpdate?.install_mode ?? downloadState?.install_mode ?? (info.platform === 'windows' ? 'installer' : info.platform === 'macos' ? 'dmg' : 'browser')
  const readyForThisVersion =
    downloadState?.status === 'ready' &&
    Boolean(appUpdate?.latest_version) &&
    downloadState.version === appUpdate?.latest_version
  const pct = downloadState?.progress != null ? Math.round(downloadState.progress) : null

  return (
    <div id="desktop-settings" className="wb-settings-stack">
      <section className="wb-settings-card" aria-labelledby="app-updates-heading">
        <div className="wb-settings-card-head">
          <h2 id="app-updates-heading">应用版本与更新</h2>
          <StatusBadge tone={appUpdate?.update_available ? 'amber' : 'neutral'}>
            {appUpdate?.update_available ? `v${info.version} → v${appUpdate.latest_version}` : `v${info.version}`}
          </StatusBadge>
        </div>
        <div className="wb-settings-card-body" aria-live="polite">
          <div className="wb-inline-actions">
            <button type="button" className="wb-btn wb-btn-secondary" disabled={checking || downloading} onClick={checkUpdate}>
              <RefreshCw size={14} className={checking ? 'wb-spin' : undefined} aria-hidden="true" />
              {checking ? '正在检查…' : '检查更新'}
            </button>
            {checkedManually && appUpdate && !appUpdate.update_available && (
              <span>{appUpdate.latest_version ? '已是最新版本' : '暂无正式版本'}</span>
            )}
          </div>
          {checkError && <div className="wb-alert wb-alert-danger">{checkError}</div>}
          {downloadState?.status === 'error' && downloadState.error && (
            <div className="wb-alert wb-alert-danger">{downloadState.error}</div>
          )}
          {appUpdate?.update_available && (
            <div className="wb-release-box">
              <div className="wb-release-head">
                <strong>发现新版本 v{appUpdate.latest_version}</strong>
                {appUpdate.size ? <span className="wb-mono-num">{formatBytes(appUpdate.size)}</span> : null}
              </div>
              {appUpdate.notes && <pre>{updateSummary(appUpdate.notes)}</pre>}

              {downloading && (
                <div className="wb-update-progress" role="status">
                  <div className="wb-update-progress-track">
                    <div
                      className="wb-update-progress-fill"
                      style={{width: `${downloadState?.status === 'verifying' ? 100 : pct ?? 15}%`}}
                    />
                  </div>
                  <span className="wb-mono-num">
                    {downloadState?.status === 'verifying'
                      ? '正在校验 SHA-256…'
                      : `${formatBytes(downloadState?.downloaded_bytes)}${downloadState?.total_bytes ? ` / ${formatBytes(downloadState.total_bytes)}` : ''}${pct != null ? ` (${pct}%)` : ''}`}
                  </span>
                </div>
              )}

              {installHint && <div className="wb-alert wb-alert-blue">{installHint}</div>}

              <div className="wb-inline-actions">
                {readyForThisVersion ? (
                  <button
                    type="button"
                    className="wb-btn wb-btn-primary"
                    disabled={installing}
                    onClick={() => void launchInstall()}
                  >
                    <Download size={14} aria-hidden="true" />
                    <span>{installing ? '正在启动…' : installMode === 'dmg' ? '打开安装包' : '退出并安装更新'}</span>
                  </button>
                ) : downloading ? (
                  <button type="button" className="wb-btn wb-btn-secondary" onClick={() => void cancelInAppDownload()}>
                    取消下载
                  </button>
                ) : appUpdate.can_download_in_app ? (
                  <button type="button" className="wb-btn wb-btn-primary" onClick={() => void startInAppDownload()}>
                    <Download size={14} aria-hidden="true" />
                    <span>应用内下载更新</span>
                  </button>
                ) : appUpdate.download_url ? (
                  <a className="wb-btn wb-btn-primary" href={appUpdate.download_url} title={appUpdate.asset_name ?? undefined}>
                    <Download size={14} aria-hidden="true" />
                    <span>{installMode === 'browser' ? '前往浏览器下载 APK' : '下载安装包'}</span>
                  </a>
                ) : null}

                {appUpdate.can_download_in_app && appUpdate.download_url && (
                  <a className="wb-btn wb-btn-ghost" href={appUpdate.download_url} title={appUpdate.asset_name ?? undefined}>
                    浏览器下载
                  </a>
                )}

                <a className="wb-btn wb-btn-secondary" href={appUpdate.release_url}>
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
      {info.can_open_data_dir && (
        <section className="wb-settings-card" aria-labelledby="cli-mcp-heading">
          <div className="wb-settings-card-head">
            <h2 id="cli-mcp-heading">CLI 与 MCP</h2>
            <StatusBadge tone={info.cli_available ? 'green' : 'neutral'}>
              {info.cli_available ? '已就绪' : '未检测到可执行文件'}
            </StatusBadge>
          </div>
          <div className="wb-settings-card-body">
            {info.cli_binary_path && (
              <code className="wb-mono-num" style={{overflowWrap: 'anywhere', whiteSpace: 'normal'}}>
                {info.cli_binary_path}
              </code>
            )}
            <div className="wb-inline-actions">
              <CopyButton label="MCP 配置" text={buildMcpClientConfig(info)} />
              <CopyButton label="CLI 命令" text={buildCliStatusCommand(info)} />
            </div>
          </div>
        </section>
      )}
    </div>
  )
}

export function SettingsPage() {
  const {state, appInfo, loading, refresh, notify} = useApp()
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
      const next = await refresh()
      if (next && !next.model.ready) {
        notify('配置已保存，请填写该服务的 API Key', 'danger')
      } else if (next) {
        notify('模型配置已保存', 'success')
      }
    } catch (err) {
      notify(err instanceof Error ? err.message : '保存模型配置失败', 'danger')
    } finally {
      setSaving(false)
    }
  }

  async function copyDiagnostics() {
    const coursesCount = state?.courses.length ?? 0
    const automationsOn = (state?.automations ?? []).filter(a => a.enabled).length
    const info = appInfo ?? (await api<AppInfo>('/app/info').catch(() => null))
    const runtime = info ? 'Tauri v' + info.version : 'Tauri'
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
                placeholder="填写服务商提供的模型 ID"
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
                placeholder={state?.model.has_key && baseUrl.trim().replace(/\/+$/, '') === state.model.base_url
                  ? '留空则沿用已保存的密钥' : '本机无鉴权服务可留空'}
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
              <span>使用 AI 线索精修或学习助手提问时，课堂文本会发送到上述模型服务，调用费用由对应服务商计费；API Key 仅保存在本机。</span>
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

            {appInfo?.platform !== 'macos' && appInfo?.platform !== 'android' && (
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
            )}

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

        {appInfo && <TauriPanel info={appInfo} />}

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
