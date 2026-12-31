import {useCallback, useEffect, useMemo, useRef, useState} from 'react'
import {
  AlertTriangle,
  BookOpen,
  ChevronDown,
  ChevronRight,
  Download,
  FileArchive,
  LogIn,
  Package,
  Plug,
  RefreshCw,
} from 'lucide-react'
import {api, ApiError} from '@/app/api'
import {useApp} from '@/app/store'
import {courseHref, packHref, settingsHref} from '@/app/router'
import type {
  BatchFetchState,
  CoursePackConfig,
  CoursePackCustomConfig,
  CoursePackOverview,
  CoursePackRunState,
  PackExportMode,
  PackFormat,
} from '@/app/types'
import {formatShortDate} from '@/shared/lib/format'
import {formatSavedMessage, saveOrDownloadFile} from '@/shared/lib/shareFile'
import {Checkbox} from '@/shared/ui/checkbox'
import {SearchSelect} from '@/shared/ui/search-select'
import {
  EmptyState,
  PageHeader,
  SkeletonBlock,
  StatusBadge,
} from '@/shared/ui/workbench'
import {
  completedCourseJobKey,
  hasExportableBatchMaterial,
  needsOverviewReconcile,
  resolvePackAvailability,
  needsPackFetch,
  selectCourseRunState,
  type CourseScopedRunState,
} from './packState'

const MIME_BY_FORMAT: Record<PackFormat, string> = {
  zip: 'application/zip',
  markdown: 'text/markdown',
  txt: 'text/plain',
  pdf: 'application/pdf',
}

function deriveFormat(custom: CoursePackCustomConfig): PackFormat {
  const hasText = custom.include_summary || custom.include_transcript
  const hasPdf = custom.include_slides_pdf
  if (!hasText && hasPdf) return 'pdf'
  return 'zip'
}

function normalizeToCustom(cfg: CoursePackConfig): CoursePackConfig {
  const isCustom = cfg.preset === 'custom'
  const custom: CoursePackCustomConfig = {
    lesson_ids: cfg.custom?.lesson_ids ?? [],
    include_slides_pdf: isCustom ? Boolean(cfg.custom?.include_slides_pdf) : cfg.preset === 'full',
    include_transcript: isCustom ? Boolean(cfg.custom?.include_transcript) : cfg.preset !== 'light',
    include_summary: isCustom ? Boolean(cfg.custom?.include_summary) : true,
    include_chapters: isCustom ? Boolean(cfg.custom?.include_summary) : true,
    include_clues: false,
  }
  return {
    ...cfg,
    preset: 'custom',
    format: deriveFormat(custom),
    custom,
  }
}

export function CoursePackPage({
  courseId,
  onNavigate,
}: {
  courseId?: string
  onNavigate: (href: string) => void
}) {
  const {state, appInfo, loading, login, enqueueAction, notify, refresh} = useApp()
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

  const selectedCourse = useMemo(
    () => courses.find(c => c.id === selectedCourseId) ?? null,
    [courses, selectedCourseId],
  )

  const [overview, setOverview] = useState<CoursePackOverview | null>(null)
  const [batch, setBatch] = useState<BatchFetchState | null>(null)
  const [config, setConfig] = useState<CoursePackConfig | null>(null)
  const [runEntry, setRunEntry] = useState<CourseScopedRunState | null>(null)
  const runState = selectCourseRunState(runEntry, selectedCourseId)
  const [loadingPack, setLoadingPack] = useState(false)
  const [startingRun, setStartingRun] = useState(false)
  const [refreshingMaterials, setRefreshingMaterials] = useState(false)
  const [error, setError] = useState('')
  const [lessonsOpen, setLessonsOpen] = useState(false)
  const [lessonFilterOpen, setLessonFilterOpen] = useState(false)
  const handledRunIdsRef = useRef<Set<string>>(new Set())
  const prevBatchRunningRef = useRef(false)
  const lastCompletedJobRef = useRef<{courseId: string; key: string}>({courseId: '', key: ''})
  const reconciledKeyRef = useRef<string>('')
  const loadSeqRef = useRef(0)

  const canPickSavePath = Boolean(appInfo?.can_pick_save_path)

  const triggerDownload = useCallback(
    async (url: string, filename: string, format: PackFormat, title: string) => {
      try {
        const outcome = await saveOrDownloadFile(
          url,
          filename,
          MIME_BY_FORMAT[format] || 'application/octet-stream',
          title,
          canPickSavePath,
        )
        if (outcome.status === 'saved') {
          notify(formatSavedMessage(outcome, filename), 'success')
        } else if (outcome.status === 'fallback') {
          const anchor = document.createElement('a')
          anchor.href = url
          anchor.download = filename
          document.body.appendChild(anchor)
          anchor.click()
          anchor.remove()
        }
        return outcome.status
      } catch (err) {
        notify(err instanceof Error ? err.message : '保存资料包失败', 'danger')
        return 'error' as const
      }
    },
    [canPickSavePath, notify],
  )

  const loadCoursePack = useCallback(async (id: string, silent = false) => {
    if (!id) return
    const seq = ++loadSeqRef.current
    if (!silent) setLoadingPack(true)
    setError('')
    try {
      const [packData, batchData, runData] = await Promise.all([
        api<CoursePackOverview>(`/courses/${encodeURIComponent(id)}/pack`),
        api<BatchFetchState>(`/courses/${encodeURIComponent(id)}/batch-fetch`),
        api<CoursePackRunState>(`/courses/${encodeURIComponent(id)}/pack/run`),
      ])
      if (loadSeqRef.current !== seq) return
      if (runData.status !== 'running' && runData.run_id && !silent) {
        handledRunIdsRef.current.add(runData.run_id)
      }
      setOverview(packData)
      setBatch(batchData)
      setConfig(normalizeToCustom(packData.config))
      setRunEntry({courseId: id, state: runData})
    } catch (err) {
      if (loadSeqRef.current !== seq) return
      setError(err instanceof Error ? err.message : '无法加载课程资料包')
    } finally {
      if (!silent && loadSeqRef.current === seq) setLoadingPack(false)
    }
  }, [])

  useEffect(() => {
    if (selectedCourseId) {
      prevBatchRunningRef.current = false
      reconciledKeyRef.current = ''
      setRunEntry(null)
      setOverview(null)
      setBatch(null)
      setConfig(null)
      void loadCoursePack(selectedCourseId)
    }
  }, [selectedCourseId, loadCoursePack])

  const courseJobRunning = Boolean(
    selectedCourseId &&
      state?.jobs.some(
        j =>
          (j.status === 'queued' || j.status === 'running') &&
          (j.kind === 'batch-fetch' || j.kind === 'course-sync') &&
          j.target === selectedCourseId,
      ),
  )
  const pipelineRunning =
    startingRun || runState?.status === 'running' || batch?.status === 'running' || courseJobRunning

  const completedJobKey = useMemo(
    () => completedCourseJobKey(state?.jobs, selectedCourseId),
    [state?.jobs, selectedCourseId],
  )

  useEffect(() => {
    prevBatchRunningRef.current = batch?.status === 'running'
  }, [batch?.status])

  useEffect(() => {
    if (!selectedCourseId) return
    const prev = lastCompletedJobRef.current
    if (prev.courseId !== selectedCourseId) {
      lastCompletedJobRef.current = {courseId: selectedCourseId, key: completedJobKey}
      return
    }
    if (!completedJobKey || prev.key === completedJobKey) return
    lastCompletedJobRef.current = {courseId: selectedCourseId, key: completedJobKey}
    void loadCoursePack(selectedCourseId, true)
  }, [selectedCourseId, completedJobKey, loadCoursePack])

  const reconcileKey = useMemo(
    () => needsOverviewReconcile(overview, batch, selectedCourseId),
    [overview, batch, selectedCourseId],
  )

  useEffect(() => {
    if (!selectedCourseId || !reconcileKey || pipelineRunning) return
    if (reconciledKeyRef.current === reconcileKey) return
    reconciledKeyRef.current = reconcileKey
    void loadCoursePack(selectedCourseId, true)
  }, [selectedCourseId, reconcileKey, pipelineRunning, loadCoursePack])

  useEffect(() => {
    if (!selectedCourseId || !runState?.run_id) return
    if (runState.status !== 'completed' && runState.status !== 'failed') return
    if (handledRunIdsRef.current.has(runState.run_id)) return
    handledRunIdsRef.current.add(runState.run_id)
    void (async () => {
      void refresh()
      if (runState.status === 'completed') {
        const result = runState.result
        if (result?.empty_diff) {
          notify(result.message || '自上次导出以来没有新增或变更课次', 'default')
        } else if (result?.download_url && result.filename) {
          const fmt: PackFormat = result.filename.endsWith('.pdf') ? 'pdf' : 'zip'
          const outcome = await triggerDownload(
            result.download_url,
            result.filename,
            fmt,
            selectedCourse?.name || 'BUAA Learn 资料包',
          )
          if (outcome === 'fallback' || outcome === 'shared') {
            notify(`已导出 ${result.included_lessons} 讲（${result.filename}）`, 'success')
          } else if (outcome === 'cancelled') {
            notify('已生成资料包，可随时点击「下载上次」选择保存位置', 'default')
          }
        }
      } else {
        notify(runState.error || '资料包导出失败', 'danger')
      }
      await loadCoursePack(selectedCourseId, true)
    })()
  }, [runState, selectedCourseId, selectedCourse?.name, loadCoursePack, notify, triggerDownload, refresh])

  useEffect(() => {
    if (!pipelineRunning || !selectedCourseId) return
    let cancelled = false
    const timer = window.setInterval(async () => {
      try {
        const [nextRun, nextBatch] = await Promise.all([
          api<CoursePackRunState>(`/courses/${encodeURIComponent(selectedCourseId)}/pack/run`),
          api<BatchFetchState>(`/courses/${encodeURIComponent(selectedCourseId)}/batch-fetch`),
        ])
        if (cancelled) return
        const batchFinished = prevBatchRunningRef.current && nextBatch.status !== 'running'
        prevBatchRunningRef.current = nextBatch.status === 'running'
        setRunEntry({courseId: selectedCourseId, state: nextRun})
        setBatch(nextBatch)
        if (batchFinished && nextRun.status !== 'completed' && nextRun.status !== 'failed') {
          void refresh()
          await loadCoursePack(selectedCourseId, true)
        }
      } catch {
        // Ignore transient poll errors.
      }
    }, 450)
    return () => {
      cancelled = true
      window.clearInterval(timer)
    }
  }, [pipelineRunning, selectedCourseId, loadCoursePack, refresh])

  const saveConfig = useCallback(
    async (next: CoursePackConfig) => {
      const sanitizedCustom: CoursePackCustomConfig = {
        ...next.custom,
        include_chapters: next.custom.include_summary,
        include_clues: false,
      }
      const normalized: CoursePackConfig = {
        ...next,
        preset: 'custom',
        format: deriveFormat(sanitizedCustom),
        custom: sanitizedCustom,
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

  const handleOneStepExport = useCallback(
    async (mode: PackExportMode) => {
      if (!selectedCourseId || !config) return
      const sanitizedCustom: CoursePackCustomConfig = {
        ...config.custom,
        include_chapters: config.custom.include_summary,
        include_clues: false,
      }
      const format = deriveFormat(sanitizedCustom)
      setStartingRun(true)
      try {
        const started = await api<CoursePackRunState>(
          `/courses/${encodeURIComponent(selectedCourseId)}/pack/run`,
          {
            method: 'POST',
            body: JSON.stringify({
              mode,
              preset: 'custom',
              format,
              max_volume_bytes: config.max_volume_bytes,
              custom: sanitizedCustom,
              sync_before_export: true,
            }),
          },
        )
        setRunEntry({courseId: selectedCourseId, state: started})
      } catch (err) {
        notify(err instanceof Error ? err.message : '无法启动导出任务', 'danger')
      } finally {
        setStartingRun(false)
      }
    },
    [selectedCourseId, config, notify],
  )

  const handleRefreshMaterials = useCallback(async () => {
    if (!selectedCourseId) return
    setRefreshingMaterials(true)
    try {
      await api(`/courses/${encodeURIComponent(selectedCourseId)}/batch-fetch`, {
        method: 'POST',
        body: JSON.stringify({scope: 'all', retry_failed_only: false}),
      })
      notify('正在同步最新课次材料', 'default')
      await Promise.all([refresh(), loadCoursePack(selectedCourseId, true)])
    } catch (err) {
      if (err instanceof ApiError && err.status === 401) {
        notify(err.message || '请先登录北航 SSO', 'danger')
      } else {
        notify(err instanceof Error ? err.message : '同步材料失败', 'danger')
      }
    } finally {
      setRefreshingMaterials(false)
    }
  }, [selectedCourseId, loadCoursePack, notify, refresh])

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
  const {availableLessons, totalLessons} = resolvePackAvailability(overview, batch)
  const incrementalCount = overview?.lessons.filter(
    item => item.status !== 'unchanged' && hasExportableBatchMaterial(item) &&
      (!config?.custom.lesson_ids.length || config.custom.lesson_ids.includes(item.lesson_id)),
  ).length ?? 0
  const hasLastExport = Boolean(overview?.last_export)
  const needsFetch = Boolean(
    state?.auth.logged_in &&
      needsPackFetch(batch, totalLessons, availableLessons),
  )

  const hasTextSelected = Boolean(
    config && (config.custom.include_summary || config.custom.include_transcript),
  )
  const hasAnyContentSelected = Boolean(
    config && (hasTextSelected || config.custom.include_slides_pdf),
  )
  const selectedLessonCount =
    !config || !overview
      ? 0
      : config.custom.lesson_ids.length === 0
        ? overview.lessons.length
        : config.custom.lesson_ids.length
  const outputHint = !config
    ? ''
    : !hasTextSelected && config.custom.include_slides_pdf
      ? selectedLessonCount > 1
        ? '按课次分课件 PDF（ZIP）'
        : '去重课件 PDF'
      : hasTextSelected && config.custom.include_slides_pdf
        ? '按课次分文件 + 课件 PDF（ZIP）'
        : '按课次分文件（ZIP）'

  const activeProgressLabel =
    runState?.status === 'running'
      ? runState.label || '正在处理…'
      : batch?.status === 'running'
        ? `正在并行获取课堂材料（${(batch.completed || 0) + (batch.partial || 0) + (batch.no_recording || 0) + (batch.failed || 0)} / ${batch.total || 0} 讲）`
        : ''
  const activePercent =
    runState?.status === 'running'
      ? runState.percent
      : batch?.status === 'running' && (batch.total || 0) > 0
        ? Math.round(
            (((batch.completed || 0) +
              (batch.partial || 0) +
              (batch.no_recording || 0) +
              (batch.failed || 0)) /
              batch.total) *
              100,
          )
        : 0

  return (
    <div className="wb-page wb-pack-page">
      <PageHeader title="AI 资料包" meta={<StatusBadge tone="green">无需 API Key</StatusBadge>} />

      {!state?.auth.logged_in && (
        <div className="wb-alert wb-alert-blue">
          <span>当前离线：已有本地材料可直接导出；登录北航 SSO 后可自动获取新课次。</span>
          <button type="button" className="wb-btn wb-btn-secondary wb-btn-sm" onClick={() => void login()}>
            登录 SSO
          </button>
        </div>
      )}

      {batch?.error && (
        <div className="wb-alert wb-alert-amber">
          <span>{batch.error}</span>
          <button type="button" className="wb-btn wb-btn-secondary wb-btn-sm" onClick={() => void login()}>
            重新登录
          </button>
        </div>
      )}

      {runState?.status === 'failed' && runState.error && (
        <div className="wb-alert wb-alert-amber">
          <AlertTriangle size={15} aria-hidden="true" />
          <span>{runState.error}</span>
        </div>
      )}

      {error && (
        <div className="wb-alert wb-alert-amber">
          <AlertTriangle size={15} aria-hidden="true" />
          <span>{error}</span>
        </div>
      )}

      {/* Prominent Course Selector Bar */}
      <section className="wb-pack-course-bar">
        <div className="wb-pack-course-bar-main">
          <span className="wb-pack-course-badge" aria-hidden="true">
            <BookOpen size={16} />
          </span>
          <div className="wb-pack-course-select-wrap">
            <span className="wb-pack-field-label">当前课程</span>
            <SearchSelect
              id="pack-course-select"
              name="pack-course"
              label="当前课程"
              placeholder="选择要导出的课程"
              options={courseOptions}
              value={selectedCourseId}
              onChange={next => onNavigate(packHref(next))}
            />
          </div>
        </div>
        <div className="wb-pack-course-bar-meta">
          {selectedCourse?.teachers && <span className="wb-pack-msg">{selectedCourse.teachers}</span>}
          {overview && (
            <StatusBadge tone={availableLessons > 0 ? 'blue' : 'neutral'}>
              已就绪 {availableLessons} / {totalLessons} 讲
            </StatusBadge>
          )}
          {state?.auth.logged_in && (
            <button
              type="button"
              className="wb-btn wb-btn-ghost wb-btn-sm"
              disabled={pipelineRunning || refreshingMaterials}
              onClick={() => void handleRefreshMaterials()}
            >
              <RefreshCw
                size={13}
                className={refreshingMaterials ? 'wb-spin' : undefined}
                aria-hidden="true"
              />
              <span>刷新材料</span>
            </button>
          )}
        </div>
      </section>

      {loadingPack && !overview ? (
        <div className="wb-skeleton-stack">
          <SkeletonBlock className="h-44 w-full" />
        </div>
      ) : overview && config ? (
        <div className="wb-pack-layout">
          <section className="wb-pack-section">
            <div className="wb-pack-field">
              <span className="wb-pack-field-label">导出内容</span>
              <div className="wb-pack-checks">
                {(
                  [
                    ['include_slides_pdf', '课件 PDF'],
                    ['include_transcript', '字幕'],
                    ['include_summary', '智学摘要与章节'],
                  ] as const
                ).map(([key, label]) => (
                  <label key={key} className="wb-pack-check-item">
                    <Checkbox
                      checked={config.custom[key]}
                      disabled={pipelineRunning}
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
                            disabled={pipelineRunning}
                            onCheckedChange={checked => {
                              const allIds = overview.lessons.map(l => l.lesson_id)
                              const base =
                                config.custom.lesson_ids.length === 0
                                  ? allIds
                                  : config.custom.lesson_ids
                              const nextIds = checked
                                ? Array.from(new Set([...base, row.lesson_id]))
                                : base.filter(id => id !== row.lesson_id)
                              if (!nextIds.length) return
                              void saveConfig({
                                ...config,
                                custom: {...config.custom, lesson_ids: nextIds.length === allIds.length ? [] : nextIds},
                              })
                            }}
                          />
                          <span>{row.title}</span>
                        </label>
                      )
                    })}
                  </div>
                )}
              </div>
            )}

            {pipelineRunning && (
              <div className="wb-pack-progress" role="status" aria-live="polite">
                <div className="wb-pack-progress-head">
                  <span className="wb-pack-progress-title">
                    <RefreshCw size={13} className="wb-spin" aria-hidden="true" />
                    {activeProgressLabel || '正在处理…'}
                  </span>
                  {activePercent > 0 && (
                    <strong className="wb-pack-progress-pct">{activePercent}%</strong>
                  )}
                </div>
                <div className="wb-pack-progress-track">
                  <div
                    className={`wb-pack-progress-fill ${activePercent === 0 ? 'is-indeterminate' : ''}`}
                    style={{width: activePercent > 0 ? `${Math.max(5, activePercent)}%` : '35%'}}
                  />
                </div>
              </div>
            )}

            <div className="wb-pack-actions-bar">
              {hasLastExport && incrementalCount > 0 ? (
                <>
                  <button
                    type="button"
                    className="wb-btn wb-btn-primary"
                    disabled={
                      pipelineRunning ||
                      !hasAnyContentSelected ||
                      (overview.lessons.length > 0 && selectedLessonCount === 0)
                    }
                    onClick={() =>
                      void handleOneStepExport(
                        (summary?.updated_lessons ?? 0) > 0 ? 'new_and_updated' : 'new_lessons_only',
                      )
                    }
                  >
                    <FileArchive size={15} aria-hidden="true" />
                    <span>
                      {pipelineRunning ? '正在处理…' : `仅导出增量 (${incrementalCount} 讲)`}
                    </span>
                  </button>
                  <button
                    type="button"
                    className="wb-btn wb-btn-secondary"
                    disabled={
                      pipelineRunning ||
                      !hasAnyContentSelected ||
                      (overview.lessons.length > 0 && selectedLessonCount === 0)
                    }
                    onClick={() => void handleOneStepExport('full')}
                  >
                    <Download size={15} aria-hidden="true" />
                    <span>重新导出完整包</span>
                  </button>
                </>
              ) : (
                <button
                  type="button"
                  className="wb-btn wb-btn-primary"
                  disabled={
                    pipelineRunning ||
                    !hasAnyContentSelected ||
                    (!needsFetch && availableLessons === 0) ||
                    (overview.lessons.length > 0 && selectedLessonCount === 0)
                  }
                  onClick={() => void handleOneStepExport('full')}
                >
                  <FileArchive size={15} aria-hidden="true" />
                  <span>
                    {pipelineRunning
                      ? '正在处理…'
                      : needsFetch
                        ? '获取并导出资料包'
                        : '导出资料包'}
                  </span>
                </button>
              )}

              {hasAnyContentSelected && <span className="wb-pack-msg">{outputHint}</span>}

              {overview.last_export && !pipelineRunning && (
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
                  <span>
                    下载上次（{overview.last_export.included_lessons} 讲 ·{' '}
                    {formatShortDate(overview.last_export.exported_at)}）
                  </span>
                </button>
              )}
            </div>
          </section>

          <section className="wb-pack-section">
            <button
              type="button"
              className="wb-pack-toggle-row"
              aria-expanded={lessonsOpen}
              onClick={() => setLessonsOpen(v => !v)}
            >
              {lessonsOpen ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
              <span>
                课次材料状态与缺失清单（{batch?.lessons.length ?? overview.lessons.length} 讲）
              </span>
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

          {appInfo?.can_open_data_dir && (
            <div className="wb-pack-mcp-hint">
              <span className="wb-pack-mcp-hint-text">
                <Plug size={14} aria-hidden="true" />
                <span>常用 Claude Code / Cursor / Codex？接入 MCP 可直接查课，免手动导出</span>
              </span>
              <button
                type="button"
                className="wb-setting-link"
                onClick={() => onNavigate(settingsHref('ai-connect'))}
              >
                <span>配置接入</span>
                <ChevronRight size={13} aria-hidden="true" />
              </button>
            </div>
          )}
        </div>
      ) : null}
    </div>
  )
}
