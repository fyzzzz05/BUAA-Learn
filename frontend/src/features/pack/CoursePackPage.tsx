import {useCallback, useEffect, useMemo, useState} from 'react'
import {
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  Download,
  FileArchive,
  LogIn,
  Package,
  RefreshCw,
  RotateCcw,
} from 'lucide-react'
import {api, ApiError} from '@/app/api'
import {useApp} from '@/app/store'
import {courseHref, packHref} from '@/app/router'
import type {
  BatchFetchState,
  CoursePackConfig,
  CoursePackCustomConfig,
  CoursePackExportResult,
  CoursePackOverview,
  PackExportMode,
  PackFormat,
} from '@/app/types'
import {formatShortDate} from '@/shared/lib/format'
import {shareOrDownloadUrl} from '@/shared/lib/shareFile'
import {Checkbox} from '@/shared/ui/checkbox'
import {SearchSelect} from '@/shared/ui/search-select'
import {
  EmptyState,
  PageHeader,
  SkeletonBlock,
  StatusBadge,
} from '@/shared/ui/workbench'

const VOLUME_OPTIONS = [
  {value: '400000', label: '400 KB · NotebookLM'},
  {value: '1000000', label: '1 MB'},
  {value: '2000000', label: '2 MB'},
  {value: '10000000', label: '不限'},
]

const MISSING_LABELS: Record<string, string> = {
  no_recording: '无回放',
  no_transcript: '无字幕',
  no_platform_summary: '缺智学摘要',
  no_slides: '缺课件',
}

const MIME_BY_FORMAT: Record<PackFormat, string> = {
  zip: 'application/zip',
  markdown: 'text/markdown',
  txt: 'text/plain',
  pdf: 'application/pdf',
}

function normalizeToCustom(cfg: CoursePackConfig): CoursePackConfig {
  if (cfg.preset === 'custom') return cfg
  const custom: CoursePackCustomConfig = {
    lesson_ids: cfg.custom?.lesson_ids ?? [],
    include_summary: true,
    include_chapters: true,
    include_transcript: cfg.preset !== 'light',
    include_clues: false,
    include_slides_pdf: cfg.preset === 'full',
  }
  return {
    ...cfg,
    preset: 'custom',
    format: deriveFormat(custom),
    custom,
  }
}

function deriveFormat(custom: CoursePackCustomConfig): PackFormat {
  const hasText = custom.include_summary || custom.include_chapters || custom.include_transcript
  const hasPdf = custom.include_slides_pdf
  if (!hasText && hasPdf) return 'pdf'
  if (hasText && hasPdf) return 'zip'
  return 'markdown'
}

export function CoursePackPage({
  courseId,
  onNavigate,
}: {
  courseId?: string
  onNavigate: (href: string) => void
}) {
  const {state, loading, login, enqueueAction, notify} = useApp()
  const courses = state?.courses ?? []

  const selectedCourseId = useMemo(() => {
    if (courseId && courses.some(c => c.id === courseId)) return courseId
    const withRec = courses.find(c => (c.recording_count || 0) > 0)
    return withRec?.id || courses[0]?.id || ''
  }, [courseId, courses])

  useEffect(() => {
    if (selectedCourseId && selectedCourseId !== courseId) {
      onNavigate(packHref(selectedCourseId))
    }
  }, [selectedCourseId, courseId, onNavigate])

  const [overview, setOverview] = useState<CoursePackOverview | null>(null)
  const [batch, setBatch] = useState<BatchFetchState | null>(null)
  const [config, setConfig] = useState<CoursePackConfig | null>(null)
  const [loadingPack, setLoadingPack] = useState(false)
  const [exporting, setExporting] = useState(false)
  const [startingBatch, setStartingBatch] = useState(false)
  const [error, setError] = useState('')
  const [lessonsOpen, setLessonsOpen] = useState(false)
  const [lessonFilterOpen, setLessonFilterOpen] = useState(false)

  const loadCoursePack = useCallback(async (id: string, silent = false) => {
    if (!id) return
    if (!silent) setLoadingPack(true)
    setError('')
    try {
      const [packData, batchData] = await Promise.all([
        api<CoursePackOverview>(`/courses/${encodeURIComponent(id)}/pack`),
        api<BatchFetchState>(`/courses/${encodeURIComponent(id)}/batch-fetch`),
      ])
      setOverview(packData)
      setBatch(batchData)
      setConfig(normalizeToCustom(packData.config))
    } catch (err) {
      setError(err instanceof Error ? err.message : '无法加载课程资料包')
    } finally {
      if (!silent) setLoadingPack(false)
    }
  }, [])

  useEffect(() => {
    if (selectedCourseId) {
      void loadCoursePack(selectedCourseId)
    }
  }, [selectedCourseId, loadCoursePack])

  const batchRunning = batch?.status === 'running' || startingBatch
  useEffect(() => {
    if (!batchRunning || !selectedCourseId) return
    const timer = window.setInterval(() => {
      void loadCoursePack(selectedCourseId, true)
    }, 800)
    return () => window.clearInterval(timer)
  }, [batchRunning, selectedCourseId, loadCoursePack])

  const saveConfig = useCallback(
    async (next: CoursePackConfig) => {
      const normalized: CoursePackConfig = {
        ...next,
        preset: 'custom',
        format: deriveFormat(next.custom),
      }
      setConfig(normalized)
      if (!selectedCourseId) return
      try {
        const saved = await api<CoursePackConfig>(
          `/courses/${encodeURIComponent(selectedCourseId)}/pack/config`,
          {method: 'PUT', body: JSON.stringify(normalized)},
        )
        setConfig(normalizeToCustom(saved))
      } catch (err) {
        notify(err instanceof Error ? err.message : '保存资料包配置失败', 'danger')
      }
    },
    [selectedCourseId, notify],
  )

  const startBatchFetch = useCallback(
    async (retryFailedOnly = false) => {
      if (!selectedCourseId) return
      setStartingBatch(true)
      try {
        await api(`/courses/${encodeURIComponent(selectedCourseId)}/batch-fetch`, {
          method: 'POST',
          body: JSON.stringify({
            scope: 'all',
            retry_failed_only: retryFailedOnly,
          }),
        })
        notify(retryFailedOnly ? '已重试失败课次' : '已开始并行获取本课材料', 'default')
        setLessonsOpen(true)
        await loadCoursePack(selectedCourseId, true)
      } catch (err) {
        if (err instanceof ApiError && err.status === 401) {
          notify(err.message || '请先登录北航 SSO 并完成录播授权', 'danger')
        } else {
          notify(err instanceof Error ? err.message : '无法启动批量获取', 'danger')
        }
      } finally {
        setStartingBatch(false)
      }
    },
    [selectedCourseId, loadCoursePack, notify],
  )

  const triggerDownload = useCallback(
    async (url: string, filename: string, format: PackFormat, title: string) => {
      const outcome = await shareOrDownloadUrl(
        url,
        filename,
        MIME_BY_FORMAT[format] || 'application/octet-stream',
        title,
      )
      if (outcome === 'fallback') {
        const anchor = document.createElement('a')
        anchor.href = url
        anchor.download = filename
        document.body.appendChild(anchor)
        anchor.click()
        anchor.remove()
      }
    },
    [],
  )

  const handleExport = useCallback(
    async (mode: PackExportMode) => {
      if (!selectedCourseId || !config || !overview) return
      const format = deriveFormat(config.custom)
      const effectiveCustom: CoursePackCustomConfig =
        config.custom.lesson_ids.length === 0
          ? {...config.custom, lesson_ids: overview.lessons.map(l => l.lesson_id)}
          : config.custom
      setExporting(true)
      try {
        const result = await api<CoursePackExportResult>(
          `/courses/${encodeURIComponent(selectedCourseId)}/pack/export`,
          {
            method: 'POST',
            body: JSON.stringify({
              mode,
              preset: 'custom',
              format,
              max_volume_bytes: config.max_volume_bytes,
              custom: effectiveCustom,
            }),
          },
        )
        if (result.empty_diff) {
          notify(result.message || '自上次导出以来没有新增或变更课次', 'default')
        } else if (result.download_url && result.filename) {
          notify(`已导出 ${result.included_lessons} 讲（${result.filename}）`, 'success')
          await triggerDownload(
            result.download_url,
            result.filename,
            format,
            overview.course_name || 'BUAA Learn 资料包',
          )
        }
        await loadCoursePack(selectedCourseId, true)
      } catch (err) {
        notify(err instanceof Error ? err.message : '资料包导出失败', 'danger')
      } finally {
        setExporting(false)
      }
    },
    [selectedCourseId, config, overview, loadCoursePack, notify, triggerDownload],
  )

  const courseOptions = useMemo(
    () =>
      courses.map(c => ({
        value: c.id,
        label: c.name,
        description: [c.teachers, c.recording_count ? `${c.recording_count} 节回放` : ''].filter(Boolean).join(' · '),
        search: `${c.name} ${c.teachers ?? ''} ${c.code ?? ''}`,
      })),
    [courses],
  )

  if (loading && !state) {
    return (
      <div className="wb-page">
        <SkeletonBlock className="h-9 w-44" />
        <SkeletonBlock className="h-44 w-full" />
      </div>
    )
  }

  if (courses.length === 0) {
    return (
      <div className="wb-page">
        <PageHeader title="AI 资料包" />
        <EmptyState
          icon={<Package size={28} />}
          title={state?.auth.logged_in ? '先同步本学期课程' : '登录北航 SSO 即可导出资料包'}
          description="无需配置模型 API Key。"
          action={
            state?.auth.logged_in ? (
              <button
                type="button"
                className="wb-btn wb-btn-primary"
                onClick={() => void enqueueAction('/sync', '正在同步本学期课程…')}
              >
                <RefreshCw size={15} aria-hidden="true" />
                <span>同步课程</span>
              </button>
            ) : (
              <button type="button" className="wb-btn wb-btn-primary" onClick={() => void login()}>
                <LogIn size={15} aria-hidden="true" />
                <span>登录北航 SSO</span>
              </button>
            )
          }
        />
      </div>
    )
  }

  const summary = overview?.summary
  const incrementalCount = (summary?.new_lessons || 0) + (summary?.updated_lessons || 0)
  const failedCount = batch?.failed || 0
  const hasLastExport = Boolean(overview?.last_export)
  const batchTotal = batch?.total || 0
  const batchDone =
    (batch?.completed || 0) + (batch?.partial || 0) + (batch?.no_recording || 0) + (batch?.failed || 0)
  const batchPercent = batchTotal > 0 ? Math.min(100, Math.round((batchDone / batchTotal) * 100)) : 0
  const fetchingLessons = (batch?.lessons ?? []).filter(l => l.status === 'fetching')

  const hasTextSelected = Boolean(
    config &&
      (config.custom.include_summary ||
        config.custom.include_chapters ||
        config.custom.include_transcript),
  )
  const hasAnyContentSelected = Boolean(
    config && (hasTextSelected || config.custom.include_slides_pdf),
  )
  const outputHint = !config
    ? ''
    : !hasTextSelected && config.custom.include_slides_pdf
      ? 'PDF'
      : hasTextSelected && config.custom.include_slides_pdf
        ? 'ZIP（Markdown + PPT PDF）'
        : 'Markdown（超限自动分卷 ZIP）'
  const selectedLessonCount =
    !config || !overview
      ? 0
      : config.custom.lesson_ids.length === 0
        ? overview.lessons.length
        : config.custom.lesson_ids.length

  return (
    <div className="wb-page wb-pack-page">
      <PageHeader
        title="AI 资料包"
        meta={<StatusBadge tone="green">无需 API Key</StatusBadge>}
        actions={
          <div className="wb-pack-header-actions">
            <div className="wb-pack-course-picker">
              <SearchSelect
                id="pack-course-select"
                name="pack-course"
                label="选择课程"
                placeholder="选择课程"
                compact
                options={courseOptions}
                value={selectedCourseId}
                onChange={next => onNavigate(packHref(next))}
              />
            </div>
            {failedCount > 0 && (
              <button
                type="button"
                className="wb-btn wb-btn-secondary"
                disabled={!state?.auth.logged_in || batchRunning}
                onClick={() => void startBatchFetch(true)}
              >
                <RotateCcw size={14} aria-hidden="true" />
                <span>重试失败 ({failedCount})</span>
              </button>
            )}
            <button
              type="button"
              className="wb-btn wb-btn-primary"
              disabled={!state?.auth.logged_in || batchRunning}
              onClick={() => void startBatchFetch(false)}
            >
              <RefreshCw
                size={14}
                className={batchRunning ? 'wb-spin' : undefined}
                aria-hidden="true"
              />
              <span>{batchRunning ? '获取中…' : '获取整学期材料'}</span>
            </button>
          </div>
        }
      />

      {!state?.auth.logged_in && (
        <div className="wb-alert wb-alert-blue">
          <span>当前离线：已有本地材料可直接导出；登录北航 SSO 后可拉取新课次。</span>
          <button type="button" className="wb-btn wb-btn-secondary wb-btn-sm" onClick={() => void login()}>
            登录 SSO
          </button>
        </div>
      )}

      {batch?.error && (
        <div className="wb-alert wb-alert-amber">
          <span>{batch.error}</span>
          <button type="button" className="wb-btn wb-btn-secondary wb-btn-sm" onClick={() => void login()}>
            重新登录续传
          </button>
        </div>
      )}

      {error && (
        <div className="wb-alert wb-alert-amber">
          <AlertTriangle size={15} aria-hidden="true" />
          <span>{error}</span>
        </div>
      )}

      {loadingPack && !overview ? (
        <div className="wb-skeleton-stack">
          <SkeletonBlock className="h-24 w-full" />
          <SkeletonBlock className="h-44 w-full" />
        </div>
      ) : overview && config ? (
        <div className="wb-pack-layout">
          <section className="wb-pack-section">
            {batchRunning && (
              <div className="wb-pack-progress" role="status" aria-live="polite">
                <div className="wb-pack-progress-head">
                  <span className="wb-pack-progress-title">
                    <RefreshCw size={13} className="wb-spin" aria-hidden="true" />
                    {batchTotal === 0
                      ? '正在同步本课录播目录…'
                      : `正在并行获取课堂材料（${batchDone} / ${batchTotal} 讲）`}
                  </span>
                  {batchTotal > 0 && <strong className="wb-pack-progress-pct">{batchPercent}%</strong>}
                </div>
                <div className="wb-pack-progress-track">
                  <div
                    className={`wb-pack-progress-fill ${batchTotal === 0 ? 'is-indeterminate' : ''}`}
                    style={{width: batchTotal > 0 ? `${Math.max(4, batchPercent)}%` : '35%'}}
                  />
                </div>
                {fetchingLessons.length > 0 && (
                  <div className="wb-pack-progress-active">
                    获取中：{fetchingLessons.map(l => l.title).join(' · ')}
                  </div>
                )}
              </div>
            )}

            <div className="wb-pack-metrics">
              <div className="wb-pack-metric">
                <span className="wb-pack-metric-label">可用课次</span>
                <strong>
                  {summary?.available_lessons ?? 0} / {summary?.total_lessons ?? 0}
                </strong>
              </div>
              <div className="wb-pack-metric">
                <span className="wb-pack-metric-label">待更新</span>
                <strong>
                  {hasLastExport
                    ? `+${summary?.new_lessons ?? 0} 新增${summary?.updated_lessons ? ` · ${summary.updated_lessons} 变更` : ''}`
                    : '首次导出'}
                </strong>
              </div>
              <div className="wb-pack-metric">
                <span className="wb-pack-metric-label">上次导出</span>
                <strong>
                  {overview.last_export
                    ? `${overview.last_export.included_lessons} 讲 · ${formatShortDate(overview.last_export.exported_at)}`
                    : '尚未导出'}
                </strong>
              </div>
              {batch && (batch.no_recording > 0 || batch.failed > 0) && (
                <div className="wb-pack-metric">
                  <span className="wb-pack-metric-label">缺失 / 失败</span>
                  <strong>
                    {batch.no_recording} 无回放{batch.failed > 0 ? ` · ${batch.failed} 失败` : ''}
                  </strong>
                </div>
              )}
            </div>

            <button
              type="button"
              className="wb-pack-toggle-row"
              aria-expanded={lessonsOpen}
              onClick={() => setLessonsOpen(v => !v)}
            >
              {lessonsOpen ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
              <span>课次材料状态与缺失清单（{batch?.lessons.length ?? overview.lessons.length} 讲）</span>
            </button>

            {lessonsOpen && (
              <div className="wb-pack-lesson-table">
                {(batch?.lessons ?? []).map(item => (
                  <div key={item.lesson_id} className="wb-pack-lesson-row">
                    <button
                      type="button"
                      className="wb-pack-lesson-name"
                      onClick={() => onNavigate(courseHref(selectedCourseId, item.lesson_id))}
                    >
                      <strong>{item.title}</strong>
                      {item.date && <span>{formatShortDate(item.date)}</span>}
                    </button>
                    <div className="wb-pack-lesson-flags">
                      <StatusBadge
                        tone={
                          item.status === 'ready'
                            ? 'green'
                            : item.status === 'failed'
                              ? 'danger'
                              : item.status === 'partial' || item.status === 'fetching'
                                ? 'amber'
                                : 'neutral'
                        }
                      >
                        {item.status === 'ready'
                          ? '完整'
                          : item.status === 'partial'
                            ? '部分可用'
                            : item.status === 'no_recording'
                              ? '无回放'
                              : item.status === 'failed'
                                ? '失败'
                                : item.status === 'fetching'
                                  ? '获取中'
                                  : '待获取'}
                      </StatusBadge>
                      {item.has_transcript && <span className="wb-pack-chip">原文</span>}
                      {item.has_summary && <span className="wb-pack-chip">智学摘要</span>}
                      {item.has_chapters && <span className="wb-pack-chip">章节</span>}
                      {item.has_slides && <span className="wb-pack-chip">PPT</span>}
                      {item.message && <span className="wb-pack-msg">{item.message}</span>}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>

          <section className="wb-pack-section">
            <div className="wb-pack-field">
              <span className="wb-pack-field-label">导出内容</span>
              <div className="wb-pack-checks">
                {(
                  [
                    ['include_summary', '智学摘要与关键词'],
                    ['include_chapters', '章节目录'],
                    ['include_transcript', '带时间戳课堂原文'],
                    ['include_slides_pdf', '去重 PPT 课件（PDF）'],
                  ] as const
                ).map(([key, label]) => (
                  <label key={key} className="wb-pack-check-item">
                    <Checkbox
                      checked={config.custom[key]}
                      onCheckedChange={checked =>
                        void saveConfig({
                          ...config,
                          custom: {...config.custom, [key]: Boolean(checked)},
                        })
                      }
                    />
                    <span>{label}</span>
                  </label>
                ))}
              </div>
            </div>

            {hasTextSelected && (
              <div className="wb-pack-config-grid">
                <div className="wb-pack-field wb-pack-field-volume">
                  <span className="wb-pack-field-label">文本单卷上限</span>
                  <SearchSelect
                    id="pack-volume-select"
                    name="pack-volume"
                    label="文本单卷上限"
                    placeholder="文本单卷上限"
                    compact
                    searchable={false}
                    options={VOLUME_OPTIONS}
                    value={String(config.max_volume_bytes || 400000)}
                    onChange={v => void saveConfig({...config, max_volume_bytes: Number(v) || 400000})}
                  />
                </div>
              </div>
            )}

            {overview.lessons.length > 0 && (
              <div>
                <button
                  type="button"
                  className="wb-pack-toggle-row"
                  aria-expanded={lessonFilterOpen}
                  onClick={() => setLessonFilterOpen(v => !v)}
                >
                  {lessonFilterOpen ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
                  <span>
                    筛选课次（已选 {selectedLessonCount} / {overview.lessons.length} 讲）
                  </span>
                </button>
                {lessonFilterOpen && (
                  <div className="wb-pack-custom-lessons">
                    {overview.lessons.map(row => {
                      const selected =
                        config.custom.lesson_ids.length === 0 ||
                        config.custom.lesson_ids.includes(row.lesson_id)
                      return (
                        <label key={row.lesson_id} className="wb-pack-check-item">
                          <Checkbox
                            checked={selected}
                            onCheckedChange={checked => {
                              const allIds = overview.lessons.map(l => l.lesson_id)
                              const base =
                                config.custom.lesson_ids.length === 0
                                  ? allIds
                                  : config.custom.lesson_ids
                              const nextIds = checked
                                ? Array.from(new Set([...base, row.lesson_id]))
                                : base.filter(id => id !== row.lesson_id)
                              void saveConfig({
                                ...config,
                                custom: {...config.custom, lesson_ids: nextIds},
                              })
                            }}
                          />
                          <span>{row.title}</span>
                          {row.missing.length > 0 && (
                            <small>
                              {row.missing.map(m => MISSING_LABELS[m] || m).join(' · ')}
                            </small>
                          )}
                        </label>
                      )
                    })}
                  </div>
                )}
              </div>
            )}

            <div className="wb-pack-actions-bar">
              {hasLastExport && incrementalCount > 0 ? (
                <>
                  <button
                    type="button"
                    className="wb-btn wb-btn-primary"
                    disabled={
                      exporting ||
                      !hasAnyContentSelected ||
                      selectedLessonCount === 0 ||
                      (summary?.available_lessons ?? 0) === 0
                    }
                    onClick={() =>
                      void handleExport(
                        (summary?.updated_lessons ?? 0) > 0 ? 'new_and_updated' : 'new_lessons_only',
                      )
                    }
                  >
                    <FileArchive size={15} aria-hidden="true" />
                    <span>{exporting ? '正在生成…' : `仅导出增量 (${incrementalCount} 讲)`}</span>
                  </button>
                  <button
                    type="button"
                    className="wb-btn wb-btn-secondary"
                    disabled={
                      exporting ||
                      !hasAnyContentSelected ||
                      selectedLessonCount === 0 ||
                      (summary?.available_lessons ?? 0) === 0
                    }
                    onClick={() => void handleExport('full')}
                  >
                    <Download size={15} aria-hidden="true" />
                    <span>导出完整包</span>
                  </button>
                </>
              ) : (
                <button
                  type="button"
                  className="wb-btn wb-btn-primary"
                  disabled={
                    exporting ||
                    !hasAnyContentSelected ||
                    selectedLessonCount === 0 ||
                    (summary?.available_lessons ?? 0) === 0
                  }
                  onClick={() => void handleExport('full')}
                >
                  <FileArchive size={15} aria-hidden="true" />
                  <span>{exporting ? '正在生成…' : '导出资料包'}</span>
                </button>
              )}

              {hasAnyContentSelected && <span className="wb-pack-msg">输出：{outputHint}</span>}

              {overview.last_export && (
                <button
                  type="button"
                  className="wb-btn wb-btn-ghost"
                  onClick={() =>
                    void triggerDownload(
                      overview.last_export!.download_url,
                      overview.last_export!.filename,
                      overview.last_export!.format,
                      overview.course_name,
                    )
                  }
                >
                  <Download size={14} aria-hidden="true" />
                  <span>下载上次包</span>
                </button>
              )}
            </div>
          </section>
        </div>
      ) : null}
    </div>
  )
}
