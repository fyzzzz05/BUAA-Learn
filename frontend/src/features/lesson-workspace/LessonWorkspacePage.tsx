import {SlidePreview} from '@/shared/ui/SlidePreview'
import {memo, useCallback, useEffect, useMemo, useRef, useState} from 'react'
import {AnimatePresence, motion} from 'motion/react'
import {
  AlertTriangle,
  ArrowLeft,
  BookOpen,
  Clock,
  Download,
  FileText,
  Images,
  ListChecks,
  MessageCircle,
  PanelLeftClose,
  PanelLeftOpen,
  Play,
  RefreshCw,
  Timer,
  X,
} from 'lucide-react'
import {api} from '@/app/api'
import {useApp} from '@/app/store'
import {assistantHref, courseHref} from '@/app/router'
import type {
  TimetableData,
  LessonSummary,
  TranscriptSegment,
} from '@/app/types'
import {formatClock, formatShortDate} from '@/shared/lib/format'
import {FileLink} from '@/shared/ui/FileLink'
import {
  EmptyState,
  SegmentedTabs,
  SkeletonBlock,
  StatusBadge,
} from '@/shared/ui/workbench'
import {lessonWeek} from './catalogue'
import {
  extractPlatformBrief,
  isNoRecordingCourseMessage,
  resolveBriefViewState,
} from './briefState'
import {lessonFindings} from './findings'
import {useLessonWorkspace} from './useLessonWorkspace'
import {ReplayVideo, SlidesGridView} from './LessonMedia'
import {lessonPath, lessonFile} from '@/app/learningApi'
import {TranscriptView} from './TranscriptView'

type LessonTab = 'timeline' | 'video' | 'transcript' | 'slides' | 'findings'

interface SourceInspectorState {
  title: string
  rangeLabel: string
  segments: TranscriptSegment[]
  highlightIds: Set<string>
  startTime?: number
}

function lessonStatusBadge(item: LessonSummary) {
  if (item.has_platform_summary) return <StatusBadge tone="amber">智学摘要</StatusBadge>
  if (item.materials_at || item.has_materials) return <StatusBadge tone="blue">材料已就绪</StatusBadge>
  if (item.has_recording) return <StatusBadge tone="blue">回放可用</StatusBadge>
  return <StatusBadge tone="neutral">尚无回放</StatusBadge>
}

const CatalogItems = memo(function CatalogItems({
  lessons,
  term,
  lessonId,
  onSelect,
}: {
  lessons: LessonSummary[]
  term?: TimetableData
  lessonId?: string
  onSelect: (item: LessonSummary) => void
}) {
  return lessons.map(item => {
    const week = lessonWeek(item.date, term)
    const active = item.id === lessonId
    return (
      <button
        key={item.id}
        type="button"
        className={`wb-catalog-item ${active ? 'is-active' : ''}`}
        aria-current={active ? 'true' : undefined}
        onClick={() => onSelect(item)}
      >
        <span className="wb-catalog-row">
          {week && <span className="wb-catalog-week">第 {week} 周</span>}
          {lessonStatusBadge(item)}
        </span>
        <strong>{item.title}</strong>
        {item.brief && <span className="wb-catalog-brief">{item.brief}</span>}
        <span className="wb-catalog-item-meta">
          {formatShortDate(item.date)}
          {item.duration ? ` · ${formatClock(item.duration)}` : ''}
        </span>
      </button>
    )
  })
})

export function LessonWorkspacePage({
  courseId,
  lessonId,
  initialTime,
  onNavigate,
}: {
  courseId: string
  lessonId?: string
  initialTime?: number | null
  onNavigate: (href: string) => void
}) {
  const {state, login, enqueueAction, notify} = useApp()
  const {
    courseData,
    loadingCourse,
    error,
    syncError,
    materialError,
    refreshCatalogue,
    reloadLesson,
    fetchMaterials,
    lessonData,
    loadingLesson,
  } = useLessonWorkspace(courseId, lessonId, onNavigate)
  const [refiningClues, setRefiningClues] = useState(false)

  const [catalogOpen, setCatalogOpen] = useState(() =>
    !lessonId || typeof window === 'undefined' || window.innerWidth > 768,
  )
  const [videoPlaybackError, setVideoPlaybackError] = useState(false)
  const [selectedVideoIdx, setSelectedVideoIdx] = useState(0)
  const [captionsEnabled, setCaptionsEnabled] = useState(true)
  const [targetSeekTime, setTargetSeekTime] = useState<number | null>(null)
  // Explicit location resets search and recenters even when the same cue is requested twice.
  const [locateRequest, setLocateRequest] = useState(0)
  const [activeSegmentId, setActiveSegmentId] = useState<string | null>(null)
  const [activeTab, setActiveTab] = useState<LessonTab>('timeline')
  const [inspector, setInspector] = useState<SourceInspectorState | null>(null)
  const [lightboxSlide, setLightboxSlide] = useState<{url: string; title: string} | null>(null)
  const videoRef = useRef<HTMLVideoElement>(null)
  const transcriptVideoRef = useRef<HTMLVideoElement>(null)

  useEffect(() => {
    setInspector(null)
    setVideoPlaybackError(false)
  }, [lessonId, lessonData])

  const appliedSeekRef = useRef<string>('')
  useEffect(() => {
    if (!lessonId || initialTime === undefined || initialTime === null || !lessonData) return
    if (lessonData.lesson?.id && lessonData.lesson.id !== lessonId) return
    const key = `${lessonId}:${Math.floor(initialTime)}`
    if (appliedSeekRef.current === key) return
    appliedSeekRef.current = key
    const segments = lessonData.materials?.segments ?? []
    let closest = segments.find(s => s.start - 0.5 <= initialTime && s.end + 0.5 >= initialTime)
    if (!closest && segments.length > 0) {
      closest = segments.reduce((best, cur) =>
        Math.abs(cur.start - initialTime) < Math.abs(best.start - initialTime) ? cur : best,
      )
    }
    const hasVideo = Boolean(
      lessonData.materials?.videos?.some(v => v.url) ||
        lessonData.materials?.video_url ||
        lessonData.materials?.ppt_video_url,
    )
    setActiveTab(hasVideo ? 'video' : 'transcript')
    setTargetSeekTime(initialTime)
    setActiveSegmentId(closest?.id ?? null)
    if (transcriptVideoRef.current && transcriptVideoRef.current.readyState >= 1) {
      transcriptVideoRef.current.currentTime = initialTime
      void transcriptVideoRef.current.play().catch(() => {})
    }
  }, [lessonId, initialTime, lessonData])

  // Persist reading/playback position for TodayPage "继续阅读"
  const progressSeconds = targetSeekTime ?? inspector?.startTime ?? initialTime ?? 0
  useEffect(() => {
    if (!courseId || !lessonId || !lessonData) return
    const timer = window.setTimeout(() => {
      void api('/today/progress', {
        method: 'PUT',
        body: JSON.stringify({
          course_id: courseId,
          lesson_id: lessonId,
          position_seconds: Math.max(0, Number(progressSeconds) || 0),
        }),
      }).catch(() => undefined)
    }, 1200)
    return () => window.clearTimeout(timer)
  }, [courseId, lessonId, lessonData, progressSeconds])

  const selectLesson = useCallback((item: LessonSummary) => {
    onNavigate(courseHref(courseId, item.id))
    if (window.innerWidth <= 768) setCatalogOpen(false)
  }, [courseId, onNavigate])

  const lesson = lessonData?.lesson
  const materials = lessonData?.materials
  const analysis = lessonData?.analysis
  const slidesPdf = lessonData?.slides_pdf

  const videoStreams = useMemo(() => {
    const streams = (materials?.videos ?? []).flatMap(({url, type = ''}) => {
      if (!url) return []
      return [{url, isPpt: /ppt/i.test(type), isTeacher: /教师|teacher/i.test(type)}]
    })
    if (!streams.length) {
      const url = materials?.video_url || materials?.ppt_video_url
      if (url) streams.push({url, isPpt: false, isTeacher: false})
    }
    return streams.sort((a, b) => Number(b.isPpt) - Number(a.isPpt)).map((stream, i) => ({
      ...stream,
      label: stream.isPpt ? 'PPT 录屏' : i === 0 ? '课堂回放' : '教室画面',
    }))
  }, [materials?.videos, materials?.video_url, materials?.ppt_video_url])

  const activeVideo = videoStreams[selectedVideoIdx] ?? videoStreams[0]
  const activeVideoUrl = lesson?.id === lessonId ? activeVideo?.url : undefined
  const audioSources = activeVideo?.isPpt
    ? videoStreams.filter(v => !v.isPpt && v.url !== activeVideoUrl)
    : []
  const companionUrl = audioSources.find(v => v.isTeacher)?.url ?? audioSources[0]?.url
  const [mountedVideoUrl, setMountedVideoUrl] = useState('')

  useEffect(() => {
    appliedSeekRef.current = ''
    setTargetSeekTime(null)
    setSelectedVideoIdx(0)
    setMountedVideoUrl('')
  }, [lessonId])

  useEffect(() => {
    if (activeTab === 'video' && activeVideoUrl && mountedVideoUrl !== activeVideoUrl) {
      setMountedVideoUrl(activeVideoUrl)
    }
  }, [activeTab, activeVideoUrl, mountedVideoUrl])

  const allSegments = useMemo(() => {
    if (materials?.segments?.length) return materials.segments
    if (analysis?.evidence) return Object.values(analysis.evidence)
    return []
  }, [materials?.segments, analysis?.evidence])

  const showTranscript = activeTab === 'transcript'
  const prepareTranscript = activeTab === 'video' && mountedVideoUrl === activeVideoUrl && allSegments.length > 0

  const subtitleTrackUrl = useMemo(() => {
    if (!lesson?.id || allSegments.length === 0) return ''
    return lessonFile(lesson.id, 'subtitles.vtt')
  }, [lesson?.id, allSegments.length])

  useEffect(() => {
    if (activeTab !== 'video') transcriptVideoRef.current?.pause()
  }, [activeTab])

  const evidenceMap = useMemo(() => {
    const map: Record<string, TranscriptSegment> = {}
    for (const s of allSegments) map[s.id] = s
    if (analysis?.evidence) {
      for (const [k, v] of Object.entries(analysis.evidence)) map[k] = v
    }
    return map
  }, [allSegments, analysis?.evidence])

  const slides = useMemo(() => materials?.slides ?? [], [materials?.slides])
  const {
    chapters: platformChapters,
    overview: platformOverview,
    keywords: platformKeywords,
    keyPoints: platformKeyPoints,
    qaPairs: platformQaPairs,
    hasBrief: hasPlatformBrief,
  } = useMemo(() => extractPlatformBrief(materials), [materials])
  const clueStatus = lessonData?.clue_status
  const cluesRefining = refiningClues || Boolean(clueStatus?.running)

  useEffect(() => {
    if (!cluesRefining || !lessonId) return
    const timer = window.setInterval(async () => {
      try {
        const res = await api<{status: string; error?: string | null}>('/clues/refine')
        if (res.status !== 'running') {
          setRefiningClues(false)
          reloadLesson()
          if (res.status === 'failed' && res.error) {
            notify(res.error, 'danger')
          }
        }
      } catch {
        // Ignore transient poll errors.
      }
    }, 800)
    return () => window.clearInterval(timer)
  }, [cluesRefining, lessonId, reloadLesson, notify])

  const triggerLessonClueRefine = useCallback(async (force = false) => {
    if (!lessonId) return
    setRefiningClues(true)
    try {
      const res = await api<{status: string; error?: string | null}>('/clues/refine', {
        method: 'POST',
        body: JSON.stringify({lesson_id: lessonId, force}),
      })
      if (res.status !== 'running') {
        setRefiningClues(false)
        reloadLesson()
        if (res.status === 'failed' && res.error) {
          notify(res.error, 'danger')
        }
      }
    } catch (err) {
      setRefiningClues(false)
      notify(err instanceof Error ? err.message : '无法触发作业与事项提取', 'danger')
    }
  }, [lessonId, reloadLesson, notify])

  const {assignments, notices} = useMemo(() => lessonFindings(lessonData), [lessonData])
  const pdfJob = state?.jobs.find(j => j.target === lessonId && j.kind === 'slides-pdf')
  const exportingPdf = pdfJob?.status === 'running' || pdfJob?.status === 'queued'

  const busyLesson = Boolean(
    lessonId &&
    state?.jobs.some(
      j =>
        j.target === lessonId &&
        (j.status === 'queued' || j.status === 'running'),
    ),
  )
  const briefViewState = resolveBriefViewState({
    hasBrief: hasPlatformBrief,
    hasMaterials: Boolean(materials),
    busyLesson,
    materialError,
    hasRecording: Boolean(lesson?.has_recording),
    loggedIn: Boolean(state?.auth.logged_in),
  })
  function openSectionSource(sec: {title: string; start: number; end: number}) {
    const inRange = allSegments.filter(s => s.start >= sec.start - 1 && s.end <= sec.end + 1)
    setInspector({
      title: sec.title,
      rangeLabel: `${formatClock(sec.start)}–${formatClock(sec.end)}`,
      segments: inRange,
      highlightIds: new Set(inRange.slice(0, 2).map(s => s.id)),
      startTime: sec.start,
    })
  }

  function openEvidenceSource(title: string, ids?: string[]) {
    if (!ids?.length) return
    const matched = ids.map(id => evidenceMap[id]).filter((s): s is TranscriptSegment => Boolean(s))
    if (!matched.length) {
      notify('暂无对应的原始字幕片段')
      return
    }
    const start = Math.min(...matched.map(m => m.start))
    const end = Math.max(...matched.map(m => m.end))
    // Include adjacent context lines for better reading comprehension
    const context = allSegments.filter(s => s.start >= start - 20 && s.end <= end + 20)
    setInspector({
      title,
      rangeLabel: `${formatClock(start)}–${formatClock(end)}`,
      segments: context.length ? context : matched,
      highlightIds: new Set(ids),
      startTime: start,
    })
  }

  function jumpVideo(seconds: number) {
    if (!videoRef.current) return
    videoRef.current.currentTime = seconds
    void videoRef.current.play().catch(() => {})
  }

  const jumpTranscriptPlayer = useCallback(
    (seconds: number, segId?: string) => {
      setTargetSeekTime(seconds)
      if (segId) setActiveSegmentId(segId)
      if (activeVideoUrl) {
        setActiveTab('video')
      }
      const el = transcriptVideoRef.current
      if (el && el.readyState >= 1) {
        el.currentTime = seconds
        void el.play().catch(() => {})
      }
    },
    [activeVideoUrl],
  )

  const handleSelectSlide = useCallback((slide: {url: string; title: string}) => {
    setLightboxSlide(slide)
  }, [])

  if (error) {
    return (
      <div className="wb-page">
        <EmptyState
          icon={<AlertTriangle size={28} />}
          title="暂时无法打开课程"
          description={error}
          action={
            <button type="button" className="wb-btn wb-btn-secondary" onClick={() => onNavigate('#/courses')}>
              返回本学期课程
            </button>
          }
        />
      </div>
    )
  }

  return (
    <div className={`wb-lesson-shell ${catalogOpen ? '' : 'is-catalog-collapsed'} ${inspector ? 'has-inspector' : ''}`}>
      {catalogOpen && (
        <div
          className="wb-mobile-drawer-backdrop"
          onClick={() => setCatalogOpen(false)}
          aria-hidden="true"
        />
      )}
      {/* Left Pane: Lesson Catalog */}
      <aside className="wb-lesson-catalog" aria-label="课程课次目录">
        <div className="wb-catalog-head">
          <button
            type="button"
            className="wb-back-btn"
            onClick={() => onNavigate('#/courses')}
          >
            <ArrowLeft size={14} aria-hidden="true" />
            <span>本学期课程</span>
          </button>
          <button
            type="button"
            className="wb-icon-btn"
            onClick={() => setCatalogOpen(false)}
            aria-label="收起课次目录"
            title="收起目录"
          >
            <PanelLeftClose size={15} />
          </button>
        </div>

        <div className="wb-catalog-course">
          {loadingCourse && !courseData ? (
            <div className="wb-skeleton-stack">
              <SkeletonBlock className="h-5 w-40" />
              <SkeletonBlock className="h-3.5 w-28" />
            </div>
          ) : (
            <>
              <h1>{courseData?.course.name}</h1>
              <p>
                {[courseData?.course.teachers, courseData?.course.code].filter(Boolean).join(' · ')}
              </p>
              <div className="wb-catalog-actions">
                <button
                  type="button"
                  className="wb-btn wb-btn-ghost wb-btn-xs"
                  onClick={() => onNavigate('#/automations')}
                >
                  <Timer size={12} aria-hidden="true" />
                  <span>自动化</span>
                </button>
              </div>
            </>
          )}
        </div>

        <div className="wb-catalog-list">
          {syncError && state?.auth.logged_in && !isNoRecordingCourseMessage(syncError) && (
            <div className="wb-catalog-error" role="alert">
              <span>{syncError}</span>
              <div className="wb-inline-actions">
                <button type="button" className="wb-btn wb-btn-secondary wb-btn-xs" onClick={refreshCatalogue}>重试</button>
                {(state?.auth.recording_authorized === false || /重新登录|录播授权/.test(syncError)) && (
                  <button type="button" className="wb-btn wb-btn-primary wb-btn-xs" onClick={() => void login()}>重新登录</button>
                )}
              </div>
            </div>
          )}
          {!courseData?.lessons.length ? (
            loadingCourse ? (
              <div className="wb-skeleton-stack" role="status" aria-label="正在加载课次">
                {Array.from({length: 5}).map((_, i) => <SkeletonBlock key={i} className="h-20 w-full" />)}
              </div>
            ) : !syncError || isNoRecordingCourseMessage(syncError) ? (
              <div className="wb-catalog-empty">
                {isNoRecordingCourseMessage(syncError)
                  ? '本课程未开通录播'
                  : state?.auth.logged_in
                    ? '暂未发布课次'
                    : '离线暂无缓存课次'}
              </div>
            ) : null
          ) : (
            <CatalogItems
              lessons={courseData.lessons}
              term={state?.timetable}
              lessonId={lessonId}
              onSelect={selectLesson}
            />
          )}
        </div>
      </aside>

      {/* Center Pane: Main Lesson Learning Area */}
      <section className="wb-lesson-stage" aria-label="课次学习区">
        {!catalogOpen && (
          <div className="wb-stage-reopen">
            <button
              type="button"
              className="wb-btn wb-btn-secondary wb-btn-xs"
              onClick={() => setCatalogOpen(true)}
            >
              <PanelLeftOpen size={14} aria-hidden="true" />
              <span>展开课次目录 ({courseData?.lessons.length ?? 0})</span>
            </button>
          </div>
        )}

        {(loadingLesson || loadingCourse) && !lesson ? (
          <div className="wb-stage-pad">
            <SkeletonBlock className="h-7 w-64 mb-3" />
            <SkeletonBlock className="h-10 w-80 mb-6" />
            <div className="wb-skeleton-stack">
              <SkeletonBlock className="h-32 w-full" />
              <SkeletonBlock className="h-32 w-full" />
              <SkeletonBlock className="h-32 w-full" />
            </div>
          </div>
        ) : !lesson ? (
          <div className="wb-stage-pad">
            <EmptyState
              icon={
                syncError && !isNoRecordingCourseMessage(syncError)
                  ? <AlertTriangle size={28} />
                  : <BookOpen size={28} />
              }
              title={
                syncError
                  ? syncError
                  : courseData?.lessons.length
                    ? '选择一节课开始学习'
                    : state?.auth.logged_in
                      ? '暂未发布课次'
                      : '离线暂无缓存课次'
              }
              action={
                syncError && !isNoRecordingCourseMessage(syncError) && state?.auth.logged_in ? (
                  <div className="wb-inline-actions">
                    <button type="button" className="wb-btn wb-btn-secondary wb-btn-sm" onClick={refreshCatalogue}>
                      <RefreshCw size={14} aria-hidden="true" />
                      <span>重试加载</span>
                    </button>
                    {(state?.auth.recording_authorized === false || /重新登录|录播授权/.test(syncError)) && (
                      <button type="button" className="wb-btn wb-btn-primary wb-btn-sm" onClick={() => void login()}>
                        重新登录
                      </button>
                    )}
                  </div>
                ) : undefined
              }
            />
          </div>
        ) : (
          <>
            <header className="wb-stage-header">
              <div className="wb-stage-title-row">
                <div>
                  <h2>{lesson.title}</h2>
                  <div className="wb-stage-meta">
                    {lesson.date && <span>{formatShortDate(lesson.date)}</span>}
                    {lesson.duration ? (
                      <span className="wb-mono-num">
                        <Clock size={12} aria-hidden="true" /> {formatClock(lesson.duration)}
                      </span>
                    ) : null}
                    {lessonStatusBadge(lesson)}
                  </div>
                </div>

                <div className="wb-stage-primary-actions">
                  {!materials && (
                    <button
                      type="button"
                      className="wb-btn wb-btn-primary"
                      disabled={!state?.auth.logged_in || !lesson.has_recording || busyLesson}
                      onClick={() => void fetchMaterials(lesson.id, '正在获取课堂材料与字幕…')}
                    >
                      <Download size={14} aria-hidden="true" />
                      <span>{busyLesson ? '获取中…' : '获取材料'}</span>
                    </button>
                  )}

                  <button
                    type="button"
                    className="wb-btn wb-btn-secondary"
                    onClick={() => onNavigate(assistantHref(`lesson:${lesson.id}`, lesson.id))}
                  >
                    <MessageCircle size={14} aria-hidden="true" />
                    <span>问学习助手</span>
                  </button>
                </div>
              </div>

              <div className="wb-stage-toolbar">
                <SegmentedTabs<LessonTab>
                  id="lesson-tabs"
                  value={activeTab}
                  onChange={setActiveTab}
                  ariaLabel="课次学习视图"
                  options={[
                    {
                      value: 'timeline',
                      label: '智学课堂速览',
                      count: platformChapters.length || undefined,
                    },
                    ...(activeVideoUrl ? [{value: 'video' as const, label: '回放视频'}] : []),
                    {value: 'transcript', label: '原始字幕', count: allSegments.length || undefined},
                    {value: 'slides', label: 'PPT 截图', count: slides.length || undefined},
                    {
                      value: 'findings',
                      label: '作业与事项',
                      count: assignments.length + notices.length || undefined,
                    },
                  ]}
                />

                <div className="wb-stage-exports">
                  {allSegments.length > 0 && (
                    <FileLink
                      className="wb-btn wb-btn-ghost wb-btn-xs"
                      href={lessonFile(lesson.id, 'transcript.txt')}
                      filename={(lesson.title || lesson.id) + "-课堂文本.txt"}
                      mime="text/plain"
                      title={lesson.course_name + ' · ' + lesson.title}
                    >
                      <FileText size={13} aria-hidden="true" />
                      <span>TXT</span>
                    </FileLink>
                  )}
                  {state?.auth.logged_in && lesson.has_recording && Boolean(materials) && (
                    <button
                      type="button"
                      className="wb-btn wb-btn-ghost wb-btn-xs"
                      disabled={busyLesson}
                      onClick={() => void fetchMaterials(lesson.id, '正在刷新课堂材料…')}
                    >
                      <RefreshCw size={13} aria-hidden="true" />
                      <span>{busyLesson ? '刷新中…' : '刷新材料'}</span>
                    </button>
                  )}
                </div>
              </div>
            </header>

            <div className={`wb-stage-scroll ${showTranscript ? 'is-transcript-mode' : ''}`}>
              {/* Tab 1: Zhixue BUAA Smart Brief */}
              {activeTab === 'timeline' && (
                <div className="wb-timeline-pane">
                  {materialError && materials && (
                    <div className="wb-brief-error-bar" role="alert">
                      <span>{materialError}</span>
                      <div className="wb-inline-actions">
                        {state?.auth.logged_in && lesson.has_recording && (
                          <button
                            type="button"
                            className="wb-btn wb-btn-secondary wb-btn-xs"
                            disabled={busyLesson}
                            onClick={() => void fetchMaterials(lesson.id, '正在重新获取课堂材料…')}
                          >
                            <RefreshCw size={13} aria-hidden="true" />
                            <span>重试</span>
                          </button>
                        )}
                        {(state?.auth.recording_authorized === false || /重新登录|录播授权/.test(materialError)) && (
                          <button
                            type="button"
                            className="wb-btn wb-btn-primary wb-btn-xs"
                            onClick={() => void login()}
                          >
                            重新登录
                          </button>
                        )}
                      </div>
                    </div>
                  )}

                  {platformKeywords.length > 0 && (
                    <div className="wb-keywords-bar" aria-label="本讲关键词">
                      <span className="wb-keywords-title">关键词</span>
                      {platformKeywords.map(kw => (
                        <span key={kw} className="wb-keyword-chip">
                          {kw}
                        </span>
                      ))}
                    </div>
                  )}

                  {briefViewState === 'brief' ? (
                    <div className="wb-platform-brief">
                      {platformOverview && (
                        <div className="wb-platform-banner">
                          <p className="wb-platform-overview">{platformOverview}</p>
                        </div>
                      )}

                      {platformKeyPoints.length > 0 && (
                        <section className="wb-platform-section" aria-label="核心要点">
                          <h3>核心要点</h3>
                          <ul className="wb-platform-points">
                            {platformKeyPoints.map((point, idx) => (
                              <li key={idx}>{point}</li>
                            ))}
                          </ul>
                        </section>
                      )}

                      {platformChapters.length > 0 && (
                        <ol className="wb-tl-feed">
                          {platformChapters.map((ch, idx) => {
                            const isInspecting =
                              inspector?.rangeLabel === `${formatClock(ch.start)}–${formatClock(ch.end)}`
                            return (
                              <li
                                key={`${ch.start}-${idx}`}
                                className={`wb-tl-card ${isInspecting ? 'is-active' : ''}`}
                              >
                                <div className="wb-tl-rail" aria-hidden="true">
                                  <span className="wb-tl-dot" />
                                  {idx < platformChapters.length - 1 && <span className="wb-tl-line" />}
                                </div>
                                <div className="wb-tl-body">
                                  <div className="wb-tl-top">
                                    <time className="wb-tl-range">
                                      {formatClock(ch.start)}–{formatClock(ch.end)}
                                    </time>
                                    {allSegments.length > 0 && (
                                      <button
                                        type="button"
                                        className={`wb-cite-pill ${isInspecting ? 'is-active' : ''}`}
                                        onClick={() =>
                                          openSectionSource({
                                            title: ch.title,
                                            start: ch.start,
                                            end: ch.end,
                                          })
                                        }
                                      >
                                        核对原话
                                      </button>
                                    )}
                                  </div>
                                  <h3>{ch.title}</h3>
                                  <p>{ch.summary}</p>
                                </div>
                              </li>
                            )
                          })}
                        </ol>
                      )}

                      {platformQaPairs.length > 0 && (
                        <section className="wb-platform-section" aria-label="课堂问答">
                          <h3>课堂问答</h3>
                          <dl className="wb-platform-qa">
                            {platformQaPairs.map((pair, idx) => (
                              <div key={idx} className="wb-platform-qa-item">
                                <dt>{pair.question}</dt>
                                <dd>{pair.answer}</dd>
                              </div>
                            ))}
                          </dl>
                        </section>
                      )}
                    </div>
                  ) : briefViewState === 'loading' ? (
                    <div className="wb-skeleton-stack" role="status" aria-label="正在获取本节课堂材料">
                      <SkeletonBlock className="h-32 w-full" />
                      <SkeletonBlock className="h-32 w-full" />
                    </div>
                  ) : briefViewState === 'no_materials' ? (
                    <EmptyState
                      compact
                      icon={<BookOpen size={24} />}
                      title="本节暂无课堂材料"
                      action={
                        state?.auth.logged_in && lesson.has_recording ? (
                          <button
                            type="button"
                            className="wb-btn wb-btn-secondary wb-btn-sm"
                            disabled={busyLesson}
                            onClick={() => void fetchMaterials(lesson.id, '正在重新获取课堂材料…')}
                          >
                            <RefreshCw size={14} aria-hidden="true" />
                            <span>重新检查</span>
                          </button>
                        ) : undefined
                      }
                    />
                  ) : briefViewState === 'error' ? (
                    <EmptyState
                      compact
                      icon={<AlertTriangle size={24} />}
                      title={materialError}
                      action={
                        <div className="wb-inline-actions">
                          {state?.auth.logged_in && lesson.has_recording && (
                            <button
                              type="button"
                              className="wb-btn wb-btn-secondary wb-btn-sm"
                              disabled={busyLesson}
                              onClick={() => void fetchMaterials(lesson.id, '正在重新获取课堂材料…')}
                            >
                              <RefreshCw size={14} aria-hidden="true" />
                              <span>重试获取</span>
                            </button>
                          )}
                          {(state?.auth.recording_authorized === false || /重新登录|录播授权/.test(materialError)) && (
                            <button
                              type="button"
                              className="wb-btn wb-btn-primary wb-btn-sm"
                              onClick={() => void login()}
                            >
                              重新登录
                            </button>
                          )}
                        </div>
                      }
                    />
                  ) : briefViewState === 'no_summary' ? (
                    <EmptyState
                      compact
                      icon={<BookOpen size={24} />}
                      title="本节暂无智学课堂速览"
                      action={
                        <div className="wb-inline-actions">
                          {activeVideoUrl && (
                            <button
                              type="button"
                              className="wb-btn wb-btn-secondary wb-btn-sm"
                              onClick={() => setActiveTab('video')}
                            >
                              <Play size={14} aria-hidden="true" />
                              <span>观看回放视频</span>
                            </button>
                          )}
                          {allSegments.length > 0 && (
                            <button
                              type="button"
                              className="wb-btn wb-btn-secondary wb-btn-sm"
                              onClick={() => setActiveTab('transcript')}
                            >
                              <FileText size={14} aria-hidden="true" />
                              <span>查看原始字幕</span>
                            </button>
                          )}
                          {slides.length > 0 && (
                            <button
                              type="button"
                              className="wb-btn wb-btn-secondary wb-btn-sm"
                              onClick={() => setActiveTab('slides')}
                            >
                              <Images size={14} aria-hidden="true" />
                              <span>浏览 PPT 截图</span>
                            </button>
                          )}
                          {state?.auth.logged_in && lesson.has_recording && (
                            <button
                              type="button"
                              className="wb-btn wb-btn-ghost wb-btn-sm"
                              disabled={busyLesson}
                              onClick={() => void fetchMaterials(lesson.id, '正在刷新课堂材料…')}
                            >
                              <RefreshCw size={14} aria-hidden="true" />
                              <span>{busyLesson ? '刷新中…' : '刷新材料'}</span>
                            </button>
                          )}
                        </div>
                      }
                    />
                  ) : briefViewState === 'no_recording' ? (
                    <EmptyState compact icon={<BookOpen size={24} />} title="本节尚无课堂回放" />
                  ) : briefViewState === 'login_required' ? (
                    <EmptyState
                      compact
                      icon={<BookOpen size={24} />}
                      title="登录后可获取课堂材料"
                      action={
                        <button
                          type="button"
                          className="wb-btn wb-btn-primary wb-btn-sm"
                          onClick={() => void login()}
                        >
                          登录学校账号
                        </button>
                      }
                    />
                  ) : (
                    <EmptyState
                      compact
                      icon={<Download size={24} />}
                      title="尚未获取课堂材料"
                      action={
                        <button
                          type="button"
                          className="wb-btn wb-btn-primary wb-btn-sm"
                          disabled={busyLesson}
                          onClick={() => void fetchMaterials(lesson.id, '正在获取课堂材料与字幕…')}
                        >
                          <Download size={14} aria-hidden="true" />
                          <span>获取材料</span>
                        </button>
                      }
                    />
                  )}
                </div>
              )}

              {/* Tab: Full-Width 16:9 Replay Video with Native WebVTT Subtitles (lazy-mounted on first visit, then kept paused to avoid AVFoundation teardown jank) */}
              {(activeTab === 'video' || (activeVideoUrl && mountedVideoUrl === activeVideoUrl)) && (
                <div
                  className="wb-video-page-pane"
                  style={activeTab === 'video' ? undefined : {display: 'none'}}
                  aria-hidden={activeTab !== 'video'}
                >
                  {!activeVideoUrl ? (
                    <EmptyState compact icon={<Play size={24} />} title="暂无可用回放视频" />
                  ) : (
                    <div className="wb-video-stage">
                      <div className="wb-video-frame">
                        <ReplayVideo
                          key={activeVideoUrl}
                          videoRef={transcriptVideoRef}
                          src={activeVideoUrl}
                          companionUrl={companionUrl}
                          subtitleTrackUrl={subtitleTrackUrl}
                          captionsEnabled={captionsEnabled}
                          seekTime={targetSeekTime}
                          playOnSeek={activeTab === 'video'}
                          onPlaybackError={setVideoPlaybackError}
                        />
                      </div>

                      <div className="wb-transcript-player-bar">
                        <div className="wb-video-stream-tabs">
                          {videoStreams.length > 1 &&
                            videoStreams.map((stream, idx) => (
                              <button
                                key={stream.url}
                                type="button"
                                className={`wb-clue-kind-pill ${selectedVideoIdx === idx ? 'is-active' : ''}`}
                                onClick={() => {
                                  const cur = transcriptVideoRef.current?.currentTime
                                  if (cur !== undefined && Number.isFinite(cur)) {
                                    setTargetSeekTime(cur)
                                  }
                                  setSelectedVideoIdx(idx)
                                }}
                              >
                                {stream.label}
                              </button>
                            ))}
                          {allSegments.length > 0 && (
                            <button
                              type="button"
                              className={`wb-clue-kind-pill ${captionsEnabled ? 'is-active' : ''}`}
                              aria-pressed={captionsEnabled}
                              onClick={() => setCaptionsEnabled(v => !v)}
                            >
                              {captionsEnabled ? '视频字幕：开' : '视频字幕：关'}
                            </button>
                          )}
                        </div>

                        {allSegments.length > 0 && (
                          <button
                            type="button"
                            className="wb-btn wb-btn-ghost wb-btn-xs"
                            onClick={() => {
                              const el = transcriptVideoRef.current
                              const cur = el?.currentTime
                              if (el && !el.paused) el.pause()
                              if (cur !== undefined && Number.isFinite(cur)) {
                                setTargetSeekTime(cur)
                                const hit = allSegments.reduce((best, seg) =>
                                  Math.abs(seg.start - cur) < Math.abs(best.start - cur) ? seg : best,
                                )
                                setActiveSegmentId(hit.id)
                                setLocateRequest(n => n + 1)
                              }
                              setActiveTab('transcript')
                            }}
                          >
                            <FileText size={13} aria-hidden="true" />
                            <span>定位到对应字幕</span>
                          </button>
                        )}
                      </div>

                      {videoPlaybackError && (
                        <div className="wb-video-fallback" role="status">
                          <span>当前视频流加载失败，可重新登录或在原回放页打开。</span>
                          {lesson?.source_url && (
                            <a
                              href={lesson.source_url}
                              target="_blank"
                              rel="noopener noreferrer"
                              className="wb-inline-link"
                            >
                              前往原回放页
                            </a>
                          )}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              )}

              {/* Keep a small, already measured window ready while the player is open. */}
              {(showTranscript || prepareTranscript) && (
                <div className="wb-transcript-layer" inert={!showTranscript}>
                  <TranscriptView
                    key={`${lesson.id}:${locateRequest}`}
                    segments={allSegments}
                    activeSegmentId={activeSegmentId}
                    onJump={jumpTranscriptPlayer}
                  />
                </div>
              )}

              {/* Tab 3: PPT Slides */}
              {activeTab === 'slides' && (
                <div className="wb-slides-pane">
                  <div className="wb-slides-bar">
                    <span className="wb-filter-count">共 {slides.length} 张课件截图</span>
                    <div className="wb-slides-actions">
                      {slidesPdf && (
                        <FileLink
                          className="wb-btn wb-btn-primary wb-btn-sm"
                          href={lessonFile(lesson.id, 'slides/pdf')}
                          filename={(lesson.title || lesson.id) + "-去重课件.pdf"}
                          mime="application/pdf"
                          title={lesson.course_name + ' · ' + lesson.title}
                        >
                          <Download size={14} aria-hidden="true" />
                          <span>下载去重 PDF · {slidesPdf.slide_count} 页</span>
                        </FileLink>
                      )}
                      <button
                        type="button"
                        className="wb-btn wb-btn-secondary wb-btn-sm"
                        disabled={!slides.length || busyLesson}
                        onClick={() =>
                          void enqueueAction(
                            lessonPath(lesson.id, 'slides/export'),
                            '正在按画面去重并生成 PDF…',
                          )
                        }
                      >
                        <Images size={14} aria-hidden="true" />
                        <span>{exportingPdf ? '正在生成 PDF…' : slidesPdf ? '重新导出 PDF' : '导出去重 PDF'}</span>
                      </button>
                    </div>
                  </div>

                  {pdfJob?.status === 'failed' && <p role="alert">{pdfJob.message || '课件导出失败，请重试'}</p>}
                  {slides.length === 0 ? (
                    <EmptyState
                      compact
                      icon={<Images size={24} />}
                      title="暂无 PPT 截图"
                      description="获取包含课件画面的回放材料后，可在此浏览并一键导出去重 PDF。"
                    />
                  ) : (
                    <SlidesGridView slides={slides} onSelect={handleSelectSlide} />
                  )}
                </div>
              )}

              {/* Tab 4: Lesson Assignments & Notices */}
              {activeTab === 'findings' && (
                <div className="wb-findings-pane">
                  {lessonData?.clues === null && (
                    <p role="alert">暂时无法读取本节课堂线索，请重新打开课次。</p>
                  )}
                  {assignments.length === 0 && notices.length === 0 ? (
                    lessonData?.clues !== null && (
                      <EmptyState
                        compact
                        icon={<ListChecks size={24} />}
                        title={
                          cluesRefining
                            ? '正在用 AI 核对本节作业与事项…'
                            : clueStatus?.state === 'no_subtitles'
                              ? busyLesson
                                ? '正在获取课堂字幕…'
                                : '本节暂无课堂字幕，无法提取作业与事项'
                              : clueStatus?.state === 'refine_failed'
                                ? clueStatus.error || 'AI 核对失败，请重试'
                                : clueStatus?.state === 'all_ignored'
                                  ? `本节原有 ${clueStatus.ignored_count} 条线索已被忽略`
                                  : clueStatus?.state === 'refined_empty'
                                    ? '已核对本节字幕，未发现作业或重要事项'
                                    : materials?.segments?.length
                                      ? clueStatus?.model_ready
                                        ? '本地规则未匹配到作业或事项'
                                        : '本地规则未匹配到作业或事项（未配置模型）'
                                      : busyLesson
                                        ? '正在获取课堂字幕…'
                                        : '本节暂无课堂字幕，无法提取作业与事项'
                        }
                        description={
                          clueStatus?.state === 'no_subtitles' && slides.length > 0 && !busyLesson
                            ? '当前仅从课堂字幕与智学摘要提取，暂不识别 PPT 截图文字。'
                            : undefined
                        }
                        action={
                          cluesRefining ? undefined : clueStatus?.state === 'all_ignored' ? (
                            <button
                              type="button"
                              className="wb-btn wb-btn-secondary wb-btn-sm"
                              onClick={() => onNavigate('#/tasks')}
                            >
                              前往作业与事项恢复
                            </button>
                          ) : clueStatus?.state === 'no_subtitles' ? (
                            state?.auth.logged_in && lesson.has_recording ? (
                              <button
                                type="button"
                                className="wb-btn wb-btn-primary wb-btn-sm"
                                disabled={busyLesson}
                                onClick={() => void fetchMaterials(lesson.id, '正在获取课堂材料与字幕…')}
                              >
                                <Download size={14} aria-hidden="true" />
                                <span>获取材料</span>
                              </button>
                            ) : undefined
                          ) : clueStatus?.model_ready ? (
                            <button
                              type="button"
                              className="wb-btn wb-btn-primary wb-btn-sm"
                              onClick={() => void triggerLessonClueRefine(true)}
                            >
                              <RefreshCw size={14} aria-hidden="true" />
                              <span>
                                {clueStatus.state === 'refine_failed'
                                  ? '重试 AI 提取'
                                  : clueStatus.state === 'refined_empty'
                                    ? '重新提取'
                                    : '用 AI 扫描本节字幕'}
                              </span>
                            </button>
                          ) : (
                            <button
                              type="button"
                              className="wb-btn wb-btn-secondary wb-btn-sm"
                              onClick={() => onNavigate('#/settings')}
                            >
                              前往模型与设置
                            </button>
                          )
                        }
                      />
                    )
                  ) : (
                    <>
                      {clueStatus?.model_ready && !clueStatus.refined && (
                        <div className="wb-slides-bar">
                          <span className="wb-filter-count">当前为本地规则初筛结果</span>
                          <button
                            type="button"
                            className="wb-btn wb-btn-secondary wb-btn-sm"
                            disabled={cluesRefining}
                            onClick={() => void triggerLessonClueRefine(false)}
                          >
                            <RefreshCw size={13} aria-hidden="true" />
                            <span>{cluesRefining ? 'AI 核对中…' : 'AI 核对'}</span>
                          </button>
                        </div>
                      )}
                      <div className="wb-findings-grid">
                        {[
                          {label: '本节作业', items: assignments, empty: '未提取到明确作业。'},
                          {label: '重要事项', items: notices, empty: '未提取到重要事项。'},
                        ].map(({label, items, empty}) => (
                          <section key={label} className="wb-findings-col">
                            <h3>{label} <span className="wb-mono-num">{items.length}</span></h3>
                            {!items.length ? <p className="wb-muted-text">{empty}</p> : (
                              <ul>
                                {items.map((item, idx) => (
                                  <li key={idx}>
                                    <p>{item.text}</p>
                                    <div className="wb-finding-foot">
                                      {item.evidence_ids?.length ? (
                                        <button
                                          type="button"
                                          className="wb-amber-pill"
                                          onClick={() => openEvidenceSource(item.text, item.evidence_ids)}
                                        >
                                          {item.start !== undefined && formatClock(item.start)} 查看原话
                                        </button>
                                      ) : null}
                                      {item.deadline && <span className="wb-deadline-tag">截止：{item.deadline}</span>}
                                      {item.hint && <span className="wb-deadline-tag">{item.hint}</span>}
                                      {item.pending && <StatusBadge tone="amber">待核对</StatusBadge>}
                                    </div>
                                  </li>
                                ))}
                              </ul>
                            )}
                          </section>
                        ))}
                      </div>
                    </>
                  )}
                </div>
              )}
            </div>
          </>
        )}
      </section>

      {/* Right Pane: Slide-in Original Transcript & Replay Inspector */}
      <AnimatePresence>
        {inspector && (
          <motion.aside
            className="wb-lesson-inspector"
            aria-label="课堂原文与回放核对"
            initial={{width: 0, opacity: 0}}
            animate={{width: 360, opacity: 1}}
            exit={{width: 0, opacity: 0}}
            transition={{duration: 0.2, ease: [0.16, 1, 0.3, 1]}}
          >
            <div className="wb-inspector-inner">
              <div className="wb-inspector-head">
                <StatusBadge tone="amber">课堂原文</StatusBadge>
                <span className="wb-mono-num">{inspector.rangeLabel}</span>
                <button
                  type="button"
                  className="wb-icon-btn"
                  onClick={() => setInspector(null)}
                  aria-label="关闭原文面板"
                >
                  <X size={15} />
                </button>
              </div>

              <div className="wb-inspector-body">
                <h4>{inspector.title}</h4>

                {activeVideoUrl && (
                  <div className="wb-inspector-video">
                    <ReplayVideo
                      key={activeVideoUrl}
                      videoRef={videoRef}
                      src={activeVideoUrl}
                      companionUrl={companionUrl}
                      subtitleTrackUrl={subtitleTrackUrl}
                      seekTime={inspector.startTime}
                      onPlaybackError={setVideoPlaybackError}
                    />
                    {videoPlaybackError && (
                      <div className="wb-video-fallback" role="status">
                        <span>当前设备暂不支持直接播放此回放流。</span>
                        {lesson?.source_url && (
                          <a
                            href={lesson.source_url}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="wb-inline-link"
                          >
                            前往原回放页
                          </a>
                        )}
                      </div>
                    )}
                    {inspector.startTime !== undefined && !videoPlaybackError && (
                      <button
                        type="button"
                        className="wb-btn wb-btn-secondary wb-btn-xs"
                        onClick={() => jumpVideo(inspector.startTime!)}
                      >
                        <Play size={12} aria-hidden="true" />
                        <span>从 {formatClock(inspector.startTime)} 播放回放</span>
                      </button>
                    )}
                  </div>
                )}

                <div className="wb-inspector-lines">
                  {inspector.segments.length === 0 ? (
                    <p className="wb-muted-text">该时间段暂无识别文本。</p>
                  ) : (
                    inspector.segments.map(seg => {
                      const hl = inspector.highlightIds.has(seg.id)
                      return (
                        <div key={seg.id} className={`wb-inspector-line ${hl ? 'is-highlight' : ''}`}>
                          <time>{formatClock(seg.start)}</time>
                          <span>{seg.text}</span>
                        </div>
                      )
                    })
                  )}
                </div>
              </div>
            </div>
          </motion.aside>
        )}
      </AnimatePresence>

      <SlidePreview slide={lightboxSlide} onClose={() => setLightboxSlide(null)} />
    </div>
  )
}
