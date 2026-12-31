import {useCallback, useEffect, useMemo, useRef, useState, type ReactNode} from 'react'
import {
  Bug,
  Check,
  ChevronRight,
  Copy,
  Download,
  ExternalLink,
  FolderOpen,
  RefreshCw,
  Trash2,
} from 'lucide-react'
import {api} from '@/app/api'
import {replaceHash, settingsHref} from '@/app/router'
import {useApp} from '@/app/store'
import type {AppInfo, AppUpdateDownloadState, DailyPreferences, NotificationCategories} from '@/app/types'
import {cn} from '@/shared/lib/utils'
import {Switch} from '@/shared/ui/switch'
import {SkeletonBlock} from '@/shared/ui/workbench'
import {ModelSetupWorkspace} from './ModelSetupWorkspace'
import {
  formatSanitizedDiagnostics,
  type SchoolDiagnosticsResponse,
} from './diagnostics'
import {
  buildAiSetupPrompt,
  buildCliStatusCommand,
  buildMcpClientConfig,
} from './mcpConfig'

type SettingsTabId = 'model' | 'general' | 'ai-connect' | 'about'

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
  auto_sync_latest: true,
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

function isSettingsTabId(value?: string): value is SettingsTabId {
  return value === 'model' || value === 'general' || value === 'ai-connect' || value === 'about'
}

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

function SettingGroup({
  id,
  title,
  meta,
  footnote,
  children,
}: {
  id?: string
  title: string
  meta?: ReactNode
  footnote?: ReactNode
  children: ReactNode
}) {
  return (
    <section className="wb-setting-group" aria-labelledby={id}>
      <div className="wb-setting-group-head">
        <h2 id={id} className="wb-setting-group-title">
          {title}
        </h2>
        {meta && <div className="wb-setting-group-meta">{meta}</div>}
      </div>
      <div className="wb-setting-list">{children}</div>
      {footnote && <p className="wb-setting-footnote">{footnote}</p>}
    </section>
  )
}

function SettingRow({
  label,
  htmlFor,
  hint,
  control,
  subrow = false,
  stacked = false,
  children,
}: {
  label: ReactNode
  htmlFor?: string
  hint?: ReactNode
  control?: ReactNode
  subrow?: boolean
  stacked?: boolean
  children?: ReactNode
}) {
  const titleNode = htmlFor ? (
    <label htmlFor={htmlFor} className="wb-setting-label-title">
      {label}
    </label>
  ) : (
    <span className="wb-setting-label-title">{label}</span>
  )

  if (stacked) {
    return (
      <div className={cn('wb-setting-row is-stacked', subrow && 'is-subrow')}>
        <div className="wb-setting-row-top">
          <div className="wb-setting-label">
            {titleNode}
            {hint && <span className="wb-setting-label-hint">{hint}</span>}
          </div>
          {control && <div className="wb-setting-control">{control}</div>}
        </div>
        {children}
      </div>
    )
  }

  return (
    <div className={cn('wb-setting-row', subrow && 'is-subrow')}>
      <div className="wb-setting-label">
        {titleNode}
        {hint && <span className="wb-setting-label-hint">{hint}</span>}
      </div>
      {control && <div className="wb-setting-control">{control}</div>}
    </div>
  )
}

function CopyButton({
  label,
  text,
  compact = false,
  iconOnly = false,
  primary = false,
}: {
  label: string
  text: string
  compact?: boolean
  iconOnly?: boolean
  primary?: boolean
}) {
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
      notify(`已复制${label}`, 'success')
    } catch {
      notify('复制失败，请检查剪贴板权限', 'danger')
    }
  }

  if (iconOnly) {
    return (
      <button
        type="button"
        className="wb-setting-ghost-btn"
        aria-label={`复制${label}`}
        onClick={() => void copy()}
      >
        {copied ? <Check size={13} aria-hidden="true" /> : <Copy size={13} aria-hidden="true" />}
        <span>{copied ? '已复制' : '复制'}</span>
      </button>
    )
  }

  return (
    <button
      type="button"
      className={cn(
        'wb-btn',
        primary ? 'wb-btn-primary' : 'wb-btn-secondary',
        compact && 'wb-btn-sm',
      )}
      onClick={() => void copy()}
    >
      {copied ? <Check size={13} aria-hidden="true" /> : <Copy size={13} aria-hidden="true" />}
      <span>{copied ? '已复制' : `复制${label}`}</span>
    </button>
  )
}

function UpdateSection({info}: {info: AppInfo}) {
  const {appUpdate, checkAppUpdate, notify} = useApp()
  const [checking, setChecking] = useState(false)
  const [checkedManually, setCheckedManually] = useState(false)
  const [checkError, setCheckError] = useState('')
  const [downloadState, setDownloadState] = useState<AppUpdateDownloadState | null>(
    appUpdate?.download_state ?? null,
  )
  const [installing, setInstalling] = useState(false)
  const [installHint, setInstallHint] = useState('')
  const autoInstallAfterDownloadRef = useRef(false)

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

  const downloading =
    downloadState?.status === 'downloading' || downloadState?.status === 'verifying'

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

  const launchInstall = useCallback(async () => {
    setInstalling(true)
    setCheckError('')
    try {
      const res = await api<{ok: boolean; install_mode: string}>('/app/update/install', {
        method: 'POST',
      })
      if (res.install_mode === 'auto_restart') {
        setInstallHint('新版本已就绪，正在自动替换并重启应用，本地数据与登录态会自动保留…')
        notify('正在自动更新并重启…', 'success')
      } else if (res.install_mode === 'dmg') {
        setInstallHint('当前目录不支持原地覆盖，已打开安装包，将 BUAA Learn 拖入「应用程序」覆盖即可。')
        notify('已打开安装包镜像', 'success')
      } else {
        setInstallHint('正在启动安装向导并退出当前版本，安装完成后本地数据与登录态会自动保留。')
        notify('已启动更新安装程序', 'success')
      }
    } catch (error) {
      setCheckError(error instanceof Error ? error.message : '无法启动安装程序，请尝试在浏览器下载。')
    } finally {
      setInstalling(false)
    }
  }, [notify])

  async function startInAppDownload() {
    setCheckError('')
    setInstallHint('')
    autoInstallAfterDownloadRef.current = true
    try {
      const st = await api<AppUpdateDownloadState>('/app/update/download', {method: 'POST'})
      setDownloadState(st)
      if (st.status === 'ready') {
        autoInstallAfterDownloadRef.current = false
        await launchInstall()
      }
    } catch (error) {
      autoInstallAfterDownloadRef.current = false
      setCheckError(error instanceof Error ? error.message : '无法开始下载更新，请改用浏览器下载。')
    }
  }

  async function cancelInAppDownload() {
    autoInstallAfterDownloadRef.current = false
    try {
      const st = await api<AppUpdateDownloadState>('/app/update/cancel', {method: 'POST'})
      setDownloadState(st)
    } catch {
      // Ignore cancel error.
    }
  }

  useEffect(() => {
    if (!autoInstallAfterDownloadRef.current) return
    if (downloadState?.status === 'ready') {
      autoInstallAfterDownloadRef.current = false
      void launchInstall()
    } else if (downloadState?.status === 'error' || downloadState?.status === 'idle') {
      autoInstallAfterDownloadRef.current = false
    }
  }, [downloadState?.status, launchInstall])

  const installMode =
    appUpdate?.install_mode ??
    downloadState?.install_mode ??
    (info.platform === 'windows' ? 'installer' : info.platform === 'macos' ? 'auto_restart' : 'browser')
  const readyForThisVersion =
    downloadState?.status === 'ready' &&
    Boolean(appUpdate?.latest_version) &&
    downloadState.version === appUpdate?.latest_version
  const pct = downloadState?.progress != null ? Math.round(downloadState.progress) : null

  return (
    <SettingGroup id="app-updates-heading" title="版本与更新">
      <SettingRow
        label="当前版本"
        hint={
          <span className="wb-mono-num">
            {appUpdate?.update_available
              ? `v${info.version} → v${appUpdate.latest_version}`
              : `v${info.version}`}
          </span>
        }
        control={
          <div className="wb-setting-inline">
            {checkedManually && appUpdate && !appUpdate.update_available && (
              <span className="wb-setting-muted-text">
                {appUpdate.latest_version ? '已是最新版本' : '暂无正式版本'}
              </span>
            )}
            <button
              type="button"
              className="wb-btn wb-btn-secondary wb-btn-sm"
              disabled={checking || downloading}
              onClick={() => void checkUpdate()}
            >
              <RefreshCw size={13} className={checking ? 'wb-spin' : undefined} aria-hidden="true" />
              <span>{checking ? '正在检查…' : '检查更新'}</span>
            </button>
          </div>
        }
      />

      {checkError && (
        <div className="wb-setting-row is-stacked" role="alert">
          <div className="wb-alert wb-alert-danger">{checkError}</div>
        </div>
      )}

      {downloadState?.status === 'error' && downloadState.error && (
        <div className="wb-setting-row is-stacked" role="alert">
          <div className="wb-alert wb-alert-danger">{downloadState.error}</div>
        </div>
      )}

      {appUpdate?.update_available && (
        <div className="wb-setting-row is-stacked" aria-live="polite">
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
                  className="wb-btn wb-btn-primary wb-btn-sm"
                  disabled={installing}
                  onClick={() => void launchInstall()}
                >
                  <Download size={13} aria-hidden="true" />
                  <span>
                    {installing
                      ? installMode === 'auto_restart'
                        ? '正在更新并重启…'
                        : '正在启动…'
                      : installMode === 'auto_restart'
                        ? '立即更新并重启'
                        : installMode === 'dmg'
                          ? '打开安装包'
                          : '退出并安装更新'}
                  </span>
                </button>
              ) : downloading ? (
                <button
                  type="button"
                  className="wb-btn wb-btn-secondary wb-btn-sm"
                  onClick={() => void cancelInAppDownload()}
                >
                  取消下载
                </button>
              ) : appUpdate.can_download_in_app ? (
                <button
                  type="button"
                  className="wb-btn wb-btn-primary wb-btn-sm"
                  onClick={() => void startInAppDownload()}
                >
                  <Download size={13} aria-hidden="true" />
                  <span>{installMode === 'auto_restart' ? '下载并更新重启' : '下载并安装更新'}</span>
                </button>
              ) : appUpdate.download_url ? (
                <a
                  className="wb-btn wb-btn-primary wb-btn-sm"
                  href={appUpdate.download_url}
                  title={appUpdate.asset_name ?? undefined}
                >
                  <Download size={13} aria-hidden="true" />
                  <span>{installMode === 'browser' ? '前往浏览器下载 APK' : '下载安装包'}</span>
                </a>
              ) : null}

              {appUpdate.can_download_in_app && appUpdate.download_url && (
                <a
                  className="wb-btn wb-btn-ghost wb-btn-sm"
                  href={appUpdate.download_url}
                  title={appUpdate.asset_name ?? undefined}
                >
                  浏览器下载
                </a>
              )}

              <a className="wb-btn wb-btn-secondary wb-btn-sm" href={appUpdate.release_url}>
                <ExternalLink size={13} aria-hidden="true" />
                <span>查看发布页</span>
              </a>
            </div>
          </div>
        </div>
      )}
    </SettingGroup>
  )
}

function AiConnectPanel({info}: {info: AppInfo}) {
  const [manualOpen, setManualOpen] = useState(false)
  const setupPrompt = useMemo(() => buildAiSetupPrompt(info), [info])
  const mcpConfig = useMemo(() => buildMcpClientConfig(info), [info])
  const statusCommand = useMemo(() => buildCliStatusCommand(info), [info])

  return (
    <div id="desktop-settings" className="wb-settings-groups">
      <SettingGroup
        id="cli-mcp-setup-heading"
        title="发给 AI 自动配置"
        footnote="无需额外 API Key；外部 AI 仅读取当前账号在本机已同步的课表、字幕、课件与作业线索。"
      >
        <SettingRow
          label="粘贴给 Claude Code、Codex、Cursor 等 AI"
          stacked
          control={<CopyButton label="提示词" text={setupPrompt} compact primary />}
        >
          <pre className="wb-setting-code is-wrap">
            <code>{setupPrompt}</code>
          </pre>
        </SettingRow>
      </SettingGroup>

      <SettingGroup id="cli-mcp-manual-heading" title="手动配置">
        <button
          type="button"
          className="wb-setting-row wb-setting-disclosure"
          aria-expanded={manualOpen}
          aria-controls="cli-mcp-manual-panel"
          onClick={() => setManualOpen(v => !v)}
        >
          <span className="wb-setting-label">
            <span className="wb-setting-label-title">MCP JSON 与 CLI 命令</span>
          </span>
          <span className="wb-setting-control">
            <ChevronRight
              size={15}
              className={cn('wb-setting-chevron', manualOpen && 'is-open')}
              aria-hidden="true"
            />
          </span>
        </button>

        {manualOpen && (
          <div id="cli-mcp-manual-panel" className="wb-setting-manual-body">
            <SettingRow
              label="MCP 配置"
              stacked
              control={<CopyButton label="配置" text={mcpConfig} compact />}
            >
              <pre className="wb-setting-code">
                <code>{mcpConfig}</code>
              </pre>
            </SettingRow>

            <SettingRow
              label="CLI 状态命令"
              stacked
              control={<CopyButton label="命令" text={statusCommand} compact />}
            >
              <pre className="wb-setting-code is-single">
                <code>{statusCommand}</code>
              </pre>
            </SettingRow>
          </div>
        )}
      </SettingGroup>

      <SettingGroup id="cli-mcp-heading" title="本机状态">
        <SettingRow
          label="CLI & MCP 服务"
          control={
            <span className="wb-setting-status">
              <span
                className={cn('wb-setting-dot', info.cli_available ? 'is-ok' : 'is-muted')}
                aria-hidden="true"
              />
              <span>{info.cli_available ? '已就绪' : '未检测到可执行文件'}</span>
            </span>
          }
        />
        {info.cli_binary_path && (
          <SettingRow
            label="程序路径"
            control={
              <div className="wb-setting-inline wb-setting-path-wrap">
                <code className="wb-setting-path">{info.cli_binary_path}</code>
                <CopyButton label="路径" text={info.cli_binary_path} iconOnly />
              </div>
            }
          />
        )}
      </SettingGroup>
    </div>
  )
}

export function SettingsPage({initialTab}: {initialTab?: string}) {
  const {state, appInfo, appUpdate, loading, notify} = useApp()
  const [activeTab, setActiveTab] = useState<SettingsTabId>(() =>
    isSettingsTabId(initialTab) ? initialTab : 'model',
  )
  const [copiedDiag, setCopiedDiag] = useState(false)
  const [prefs, setPrefs] = useState<DailyPreferences>(DEFAULT_PREFS)
  const [savingPrefs, setSavingPrefs] = useState(false)
  const [openingData, setOpeningData] = useState(false)
  const [openDataError, setOpenDataError] = useState('')
  const [slideCache, setSlideCache] = useState<{bytes: number; files: number} | null>(null)
  const [clearingCache, setClearingCache] = useState(false)
  const tabRefs = useRef<Partial<Record<SettingsTabId, HTMLButtonElement | null>>>({})

  const tabs = useMemo(() => {
    const list: {id: SettingsTabId; label: string; dot?: boolean}[] = [
      {id: 'model', label: '模型服务', dot: Boolean(state && !state.model.ready)},
      {id: 'general', label: '常规与通知'},
    ]
    if (appInfo?.can_open_data_dir) {
      list.push({id: 'ai-connect', label: '外部 AI 接入'})
    }
    list.push({id: 'about', label: '更新与关于', dot: Boolean(appUpdate?.update_available)})
    return list
  }, [appInfo?.can_open_data_dir, appUpdate?.update_available, state])

  useEffect(() => {
    if (isSettingsTabId(initialTab)) {
      setActiveTab(initialTab)
    }
  }, [initialTab])

  useEffect(() => {
    if (!tabs.some(tab => tab.id === activeTab)) {
      if (activeTab === 'ai-connect' && appInfo === null) return
      setActiveTab('model')
    }
  }, [tabs, activeTab, appInfo])

  const selectTab = useCallback((next: SettingsTabId) => {
    setActiveTab(next)
    const targetHash = next === 'model' ? '#/settings' : settingsHref(next)
    replaceHash(targetHash)
  }, [])

  useEffect(() => {
    void api<DailyPreferences>('/notifications/settings')
      .then(res => setPrefs({...DEFAULT_PREFS, ...res}))
      .catch(() => undefined)
  }, [])

  useEffect(() => {
    if (activeTab !== 'general') return
    void api<{bytes: number; files: number}>('/app/slide-cache')
      .then(res => setSlideCache(res))
      .catch(() => undefined)
  }, [activeTab])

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

  async function openDataDir() {
    setOpeningData(true)
    setOpenDataError('')
    try {
      const result = await api<{ok: boolean; message?: string}>('/app/open-data-dir', {
        method: 'POST',
      })
      if (!result.ok) setOpenDataError(result.message || '无法打开数据目录。')
    } catch (error) {
      setOpenDataError(error instanceof Error ? error.message : '无法打开数据目录。')
    } finally {
      setOpeningData(false)
    }
  }

  async function clearSlideCache() {
    setClearingCache(true)
    try {
      const res = await api<{cleared_bytes: number; cleared_files: number; bytes: number; files: number}>(
        '/app/slide-cache',
        {method: 'DELETE'},
      )
      setSlideCache({bytes: res.bytes, files: res.files})
      notify(
        res.cleared_bytes > 0
          ? `已清理 ${formatBytes(res.cleared_bytes)} PPT 图片缓存`
          : '当前没有可清理的 PPT 图片缓存',
        'success',
      )
    } catch (error) {
      notify(error instanceof Error ? error.message : '清理图片缓存失败', 'danger')
    } finally {
      setClearingCache(false)
    }
  }

  async function copyDiagnostics() {
    const [info, schoolDiagnostics] = await Promise.all([
      appInfo ? Promise.resolve(appInfo) : api<AppInfo>('/app/info').catch(() => null),
      api<SchoolDiagnosticsResponse>('/diagnostics/school').catch(() => null),
    ])
    const lines = formatSanitizedDiagnostics({
      state,
      appInfo: info,
      schoolDiagnostics,
      navigatorPlatform: navigator.platform,
    })
    try {
      await navigator.clipboard.writeText(lines)
      setCopiedDiag(true)
      notify('已复制脱敏诊断信息（不含 API Key 与个人学号）', 'success')
      window.setTimeout(() => setCopiedDiag(false), 1800)
    } catch {
      notify('复制失败，请检查剪贴板权限', 'danger')
    }
  }

  function handleTabKeyDown(e: React.KeyboardEvent<HTMLButtonElement>, index: number) {
    let nextIndex = -1
    if (e.key === 'ArrowRight') nextIndex = (index + 1) % tabs.length
    else if (e.key === 'ArrowLeft') nextIndex = (index - 1 + tabs.length) % tabs.length
    else if (e.key === 'Home') nextIndex = 0
    else if (e.key === 'End') nextIndex = tabs.length - 1
    if (nextIndex === -1) return
    e.preventDefault()
    const nextTab = tabs[nextIndex]!
    selectTab(nextTab.id)
    tabRefs.current[nextTab.id]?.focus()
  }

  if (loading && !state) {
    return (
      <div className="wb-page wb-settings-page">
        <div className="wb-settings-shell">
          <SkeletonBlock className="h-9 w-72 mb-6" />
          <SkeletonBlock className="h-56 w-full" />
        </div>
      </div>
    )
  }

  const showBackgroundResident =
    appInfo?.platform !== 'macos' && appInfo?.platform !== 'android'

  return (
    <div className="wb-page wb-settings-page">
      <div className="wb-settings-shell">
        <header className="wb-settings-header">
          <nav className="wb-settings-tabs" role="tablist" aria-label="设置分区">
            {tabs.map((tab, index) => {
              const active = tab.id === activeTab
              return (
                <button
                  key={tab.id}
                  ref={el => {
                    tabRefs.current[tab.id] = el
                  }}
                  type="button"
                  role="tab"
                  id={`settings-tab-${tab.id}`}
                  aria-selected={active}
                  aria-controls={`settings-panel-${tab.id}`}
                  tabIndex={active ? 0 : -1}
                  className={cn('wb-settings-tab', active && 'is-active')}
                  onClick={() => selectTab(tab.id)}
                  onKeyDown={e => handleTabKeyDown(e, index)}
                >
                  <span>{tab.label}</span>
                  {tab.dot && <span className="wb-settings-tab-dot" aria-hidden="true" />}
                </button>
              )
            })}
          </nav>
        </header>

        {activeTab === 'model' && (
          <div
            role="tabpanel"
            id="settings-panel-model"
            aria-labelledby="settings-tab-model"
          >
            <ModelSetupWorkspace />
          </div>
        )}

        {activeTab === 'general' && (
          <div
            role="tabpanel"
            id="settings-panel-general"
            aria-labelledby="settings-tab-general"
            className="wb-settings-groups"
          >
            <SettingGroup id="auto-sync-heading" title="课堂同步">
              <SettingRow
                label="自动同步最新课堂数据"
                hint="后台同步近期课次的字幕、速览与线索，不下载 PPT 原图"
                control={
                  <Switch
                    checked={prefs.auto_sync_latest}
                    disabled={savingPrefs}
                    onCheckedChange={v =>
                      void updatePrefs({...prefs, auto_sync_latest: Boolean(v)})
                    }
                    aria-label="自动同步最新课堂数据"
                  />
                }
              />

              <SettingRow
                label="PPT 图片缓存"
                hint={
                  slideCache
                    ? slideCache.bytes > 0
                      ? `${formatBytes(slideCache.bytes)}（${slideCache.files} 张）`
                      : '暂无缓存'
                    : '读取中…'
                }
                control={
                  <button
                    type="button"
                    className="wb-btn wb-btn-secondary wb-btn-sm"
                    disabled={clearingCache || !slideCache || slideCache.bytes === 0}
                    onClick={() => void clearSlideCache()}
                  >
                    <Trash2 size={13} aria-hidden="true" />
                    <span>{clearingCache ? '清理中…' : '清理缓存'}</span>
                  </button>
                }
              />
            </SettingGroup>

            <SettingGroup id="daily-notif-heading" title="课堂提醒">
              <SettingRow
                label="接收课堂更新提醒"
                hint="关闭后仍可在「今日」查看汇总"
                control={
                  <Switch
                    checked={prefs.enabled}
                    disabled={savingPrefs}
                    onCheckedChange={v => void updatePrefs({...prefs, enabled: Boolean(v)})}
                    aria-label="接收课堂更新提醒"
                  />
                }
              />

              {prefs.enabled &&
                NOTIF_CATEGORY_LABELS.map(([key, label]) => (
                  <SettingRow
                    key={key}
                    subrow
                    label={label}
                    control={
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
                    }
                  />
                ))}

              <SettingRow
                label="免打扰时段"
                control={
                  <div className="wb-pref-quiet-controls">
                    <input
                      type="time"
                      className="wb-search-date-input wb-pref-time-input wb-setting-time"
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
                    <span className="wb-setting-muted-text">–</span>
                    <input
                      type="time"
                      className="wb-search-date-input wb-pref-time-input wb-setting-time"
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
                }
              />
            </SettingGroup>

            <SettingGroup id="desktop-behavior-heading" title="桌面端">
              {showBackgroundResident && (
                <SettingRow
                  label="关闭窗口时保持后台驻留"
                  hint="关闭后将直接退出应用"
                  control={
                    <Switch
                      checked={prefs.desktop_background_resident}
                      disabled={savingPrefs}
                      onCheckedChange={v =>
                        void updatePrefs({
                          ...prefs,
                          desktop_background_resident: Boolean(v),
                        })
                      }
                      aria-label="桌面端后台驻留"
                    />
                  }
                />
              )}

              <SettingRow
                label="开机自动启动"
                control={
                  <Switch
                    checked={prefs.desktop_autostart}
                    disabled={savingPrefs}
                    onCheckedChange={v =>
                      void updatePrefs({...prefs, desktop_autostart: Boolean(v)})
                    }
                    aria-label="开机自动启动"
                  />
                }
              />

              {appInfo?.can_open_data_dir && (
                <SettingRow
                  label="本地数据目录"
                  control={
                    <button
                      type="button"
                      className="wb-btn wb-btn-secondary wb-btn-sm"
                      disabled={openingData}
                      onClick={() => void openDataDir()}
                    >
                      <FolderOpen size={13} aria-hidden="true" />
                      <span>打开目录</span>
                    </button>
                  }
                />
              )}

              {openDataError && (
                <div className="wb-setting-row is-stacked" role="alert">
                  <div className="wb-alert wb-alert-danger">{openDataError}</div>
                </div>
              )}
            </SettingGroup>
          </div>
        )}

        {activeTab === 'ai-connect' && appInfo?.can_open_data_dir && (
          <div
            role="tabpanel"
            id="settings-panel-ai-connect"
            aria-labelledby="settings-tab-ai-connect"
          >
            <AiConnectPanel info={appInfo} />
          </div>
        )}

        {activeTab === 'about' && (
          <div
            role="tabpanel"
            id="settings-panel-about"
            aria-labelledby="settings-tab-about"
            className="wb-settings-groups"
          >
            {appInfo && <UpdateSection info={appInfo} />}

            <SettingGroup id="about-oss-heading" title="诊断与反馈">
              <SettingRow
                label="脱敏诊断信息"
                control={
                  <button
                    type="button"
                    className="wb-btn wb-btn-secondary wb-btn-sm"
                    onClick={() => void copyDiagnostics()}
                  >
                    {copiedDiag ? (
                      <Check size={13} aria-hidden="true" />
                    ) : (
                      <Copy size={13} aria-hidden="true" />
                    )}
                    <span>{copiedDiag ? '已复制' : '复制诊断信息'}</span>
                  </button>
                }
              />

              <SettingRow
                label="问题与建议"
                control={
                  <a
                    className="wb-btn wb-btn-secondary wb-btn-sm"
                    href="https://github.com/fyzzzz05/BUAA-Learn/issues/new/choose"
                    target="_blank"
                    rel="noopener noreferrer"
                  >
                    <Bug size={13} aria-hidden="true" />
                    <span>前往反馈</span>
                  </a>
                }
              />

              <SettingRow
                label="开源项目"
                hint="MIT License"
                control={
                  <div className="wb-setting-links">
                    <a
                      className="wb-setting-link"
                      href="https://fyzzzz05.github.io/BUAA-Learn/"
                      target="_blank"
                      rel="noopener noreferrer"
                    >
                      <span>项目主页</span>
                      <ExternalLink size={12} aria-hidden="true" />
                    </a>
                    <a
                      className="wb-setting-link"
                      href="https://github.com/fyzzzz05/BUAA-Learn"
                      target="_blank"
                      rel="noopener noreferrer"
                    >
                      <span>GitHub</span>
                      <ExternalLink size={12} aria-hidden="true" />
                    </a>
                    <a
                      className="wb-setting-link"
                      href="https://github.com/fyzzzz05/BUAA-Learn/blob/main/CHANGELOG.md"
                      target="_blank"
                      rel="noopener noreferrer"
                    >
                      <span>更新日志</span>
                      <ExternalLink size={12} aria-hidden="true" />
                    </a>
                  </div>
                }
              />
            </SettingGroup>
          </div>
        )}
      </div>
    </div>
  )
}
