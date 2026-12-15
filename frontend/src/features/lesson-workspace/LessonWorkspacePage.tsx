import {memo, useCallback, useDeferredValue, useEffect, useMemo, useRef, useState} from 'react'
import {AnimatePresence, motion} from 'motion/react'
import {
  AlertTriangle,
  ArrowLeft,
  BookOpen,
  ChevronRight,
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
  Search,
  Sparkles,
  Timer,
  X,
} from 'lucide-react'
import {api} from '@/app/api'
import {useApp} from '@/app/store'
import {assistantHref, courseHref} from '@/app/router'
import type {
  CourseDetailPayload,
  LessonDetailPayload,
  LessonSummary,
  SlideItem,
  TimelineSection,
  TranscriptSegment,
} from '@/app/types'
import {formatClock, formatShortDate, readStorage, writeStorage} from '@/shared/lib/format'
import {shareOrDownloadUrl} from '@/shared/lib/shareFile'
import {
  EmptyState,
  SegmentedTabs,
  SkeletonBlock,
  StatusBadge,
} from '@/shared/ui/workbench'

type LessonTab = 'timeline' | 'video' | 'transcript' | 'slides' | 'findings'

interface SourceInspectorState {
  title: string
  rangeLabel: string
  segments: TranscriptSegment[]
  highlightIds: Set<string>
  startTime?: number
}

const VIRTUAL_OVERSCAN = 12
const VIRTUAL_BUFFER = 5
const SLIDES_BATCH = 32

function findOffsetIndex(offsets: Float64Array, targetY: number): number {
  let lo = 0
  let hi = offsets.length - 2
  if (hi < 0) return 0
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1
    if (offsets[mid] <= targetY) {
      lo = mid
    } else {
      hi = mid - 1
    }
  }
  return lo
}

function syncCaptionTrackMode(el: HTMLVideoElement | null, enabled: boolean) {
  if (!el || !el.textTracks) return
  for (let i = 0; i < el.textTracks.length; i += 1) {
    el.textTracks[i].mode = enabled ? 'showing' : 'hidden'
  }
}

const TranscriptView = memo(function TranscriptView({
  segments,
  activeSegmentId,
  onJump,
}: {
  segments: TranscriptSegment[]
  activeSegmentId: string | null
  onJump: (seconds: number, segId?: string) => void
}) {
  const [query, setQuery] = useState('')
  const deferredQuery = useDeferredValue(query)
  const viewportRef = useRef<HTMLDivElement | null>(null)
  const [viewportMetrics, setViewportMetrics] = useState({width: 720, height: 600})

  const filtered = useMemo(() => {
    const q = deferredQuery.trim().toLocaleLowerCase()
    if (!q) return segments
    return segments.filter(s => s.text.toLocaleLowerCase().includes(q))
  }, [segments, deferredQuery])

  // Precompute prefix-sum vertical offsets in O(n) (<0.1ms for 2,000 rows)
  const offsets = useMemo(() => {
    const n = filtered.length
    const arr = new Float64Array(n + 1)
    const textWidth = Math.max(220, viewportMetrics.width - 124)
    const charsPerLine = Math.max(14, Math.floor(textWidth / 14.5))
    let y = 0
    for (let i = 0; i < n; i += 1) {
      arr[i] = y
      const len = filtered[i].text.length
      const lines = Math.max(1, Math.ceil(len / charsPerLine))
      y += lines * 25 + 22
    }
    arr[n] = y
    return arr
  }, [filtered, viewportMetrics.width])

  const totalHeight = offsets[filtered.length] || 0

  const computeRangeForScroll = useCallback(
    (scrollTop: number, viewHeight: number) => {
      const n = filtered.length
      if (n === 0) return {start: 0, end: 0}
      const first = findOffsetIndex(offsets, Math.max(0, scrollTop))
      const last = findOffsetIndex(offsets, scrollTop + Math.max(300, viewHeight))
      return {
        start: Math.max(0, first - VIRTUAL_OVERSCAN),
        end: Math.min(n, last + VIRTUAL_OVERSCAN + 1),
      }
    },
    [filtered.length, offsets],
  )

  const [range, setRange] = useState(() => {
    const n = filtered.length
    if (n === 0) return {start: 0, end: 0}
    if (activeSegmentId) {
      const idx = filtered.findIndex(s => s.id === activeSegmentId)
      if (idx >= 0) {
        return {
          start: Math.max(0, idx - 16),
          end: Math.min(n, idx + 24),
        }
      }
    }
    return {start: 0, end: Math.min(n, 36)}
  })
  const offsetsRef = useRef(offsets)
  offsetsRef.current = offsets
  const rangeRef = useRef(range)
  rangeRef.current = range

  useEffect(() => {
    setQuery('')
  }, [segments])

  // Track viewport size cleanly with a single ResizeObserver
  useEffect(() => {
    const el = viewportRef.current
    if (!el) return
    const update = () => {
      const w = Math.round(el.clientWidth)
      const h = Math.round(el.clientHeight)
      if (w > 0 && h > 0) {
        setViewportMetrics(prev => (prev.width === w && prev.height === h ? prev : {width: w, height: h}))
      }
    }
    update()
    if (typeof ResizeObserver === 'undefined') return
    const ro = new ResizeObserver(update)
    ro.observe(el)
    return () => ro.disconnect()
  }, [])

  // Center viewport immediately on activeSegmentId or top only when data/query/target changes (not on resize)
  useEffect(() => {
    const el = viewportRef.current
    const n = filtered.length
    if (n === 0) {
      setRange({start: 0, end: 0})
      return
    }
    const curOffsets = offsetsRef.current
    const viewH = el?.clientHeight || 600
    if (activeSegmentId && !deferredQuery.trim()) {
      const idx = filtered.findIndex(s => s.id === activeSegmentId)
      if (idx >= 0) {
        const targetTop = Math.max(0, curOffsets[idx] - viewH * 0.42)
        if (el) el.scrollTop = targetTop
        const first = findOffsetIndex(curOffsets, targetTop)
        const last = findOffsetIndex(curOffsets, targetTop + viewH)
        setRange({
          start: Math.max(0, first - VIRTUAL_OVERSCAN),
          end: Math.min(n, last + VIRTUAL_OVERSCAN + 1),
        })
        return
      }
    }
    if (el) el.scrollTop = 0
    const last = findOffsetIndex(curOffsets, viewH)
    setRange({
      start: 0,
      end: Math.min(n, last + VIRTUAL_OVERSCAN + 1),
    })
  }, [filtered, deferredQuery, activeSegmentId])

  // Re-clamp visible slice on resize without losing current scrollTop
  useEffect(() => {
    const el = viewportRef.current
    if (!el || filtered.length === 0) return
    setRange(computeRangeForScroll(el.scrollTop, viewportMetrics.height))
  }, [viewportMetrics.width, viewportMetrics.height, filtered.length, computeRangeForScroll])

  // Passive rAF-throttled scroll handler with hysteresis (almost zero React updates while scrolling)
  useEffect(() => {
    const el = viewportRef.current
    if (!el) return
    let rafId = 0
    const onScroll = () => {
      if (rafId) return
      rafId = window.requestAnimationFrame(() => {
        rafId = 0
        const top = el.scrollTop
        const height = el.clientHeight || 600
        const first = findOffsetIndex(offsets, Math.max(0, top))
        const last = findOffsetIndex(offsets, top + height)
        const cur = rangeRef.current
        const needTop = first < cur.start + VIRTUAL_BUFFER && cur.start > 0
        const needBottom = last > cur.end - VIRTUAL_BUFFER && cur.end < filtered.length
        if (needTop || needBottom) {
          setRange({
            start: Math.max(0, first - VIRTUAL_OVERSCAN),
            end: Math.min(filtered.length, last + VIRTUAL_OVERSCAN + 1),
          })
        }
      })
    }
    el.addEventListener('scroll', onScroll, {passive: true})
    return () => {
      el.removeEventListener('scroll', onScroll)
      if (rafId) window.cancelAnimationFrame(rafId)
    }
  }, [offsets, filtered.length])

  const visibleSegments = useMemo(
    () => filtered.slice(range.start, range.end),
    [filtered, range.start, range.end],
  )
  const topOffset = offsets[range.start] || 0

  return (
    <div className="wb-transcript-pane">
      <div className="wb-transcript-bar">
        <div className="wb-search-input">
          <Search size={15} aria-hidden="true" />
          <input
            type="text"
            value={query}
            onChange={e => setQuery(e.target.value)}
            placeholder="在课堂原话中搜索关键词…"
            aria-label="查找课堂原话"
          />
        </div>
        <span className="wb-filter-count">
          {deferredQuery.trim()
            ? `命中 ${filtered.length} / ${segments.length} 段`
            : `共 ${segments.length} 段`}
        </span>
      </div>

      {filtered.length === 0 ? (
        <EmptyState
          compact
          icon={<FileText size={24} />}
          title={segments.length ? '没有匹配的课堂原话' : '暂无课堂识别文本'}
          action={
            query ? (
              <button
                type="button"
                className="wb-btn wb-btn-secondary"
                onClick={() => setQuery('')}
              >
                清空搜索
              </button>
            ) : undefined
          }
        />
      ) : (
        <div ref={viewportRef} className="wb-transcript-viewport">
          <div className="wb-transcript-spacer" style={{height: `${totalHeight}px`}}>
            <div
              className="wb-transcript-window"
              style={{transform: `translate3d(0, ${topOffset}px, 0)`}}
            >
              {visibleSegments.map(seg => {
                const isActive = activeSegmentId === seg.id
                return (
                  <button
                    key={seg.id}
                    type="button"
                    className={`wb-transcript-row is-clickable ${isActive ? 'is-active' : ''}`}
                    onClick={() => onJump(seg.start, seg.id)}
                  >
                    <time>{formatClock(seg.start)}</time>
                    <p>{seg.text}</p>
                  </button>
                )
              })}
            </div>
          </div>
        </div>
      )}
    </div>
  )
})

const SlidesGridView = memo(function SlidesGridView({
  slides,
  onSelect,
}: {
  slides: SlideItem[]
  onSelect: (slide: {url: string; title: string}) => void
}) {
  const [visibleCount, setVisibleCount] = useState(SLIDES_BATCH)
  const sentinelRef = useRef<HTMLDivElement | null>(null)

  useEffect(() => {
    setVisibleCount(SLIDES_BATCH)
  }, [slides])

  useEffect(() => {
    const sentinel = sentinelRef.current
    if (!sentinel || visibleCount >= slides.length) return
    if (typeof IntersectionObserver === 'undefined') return
    const observer = new IntersectionObserver(
      entries => {
        if (entries.some(e => e.isIntersecting)) {
          setVisibleCount(prev => Math.min(slides.length, prev + SLIDES_BATCH))
        }
      },
      {rootMargin: '500px 0px'},
    )
    observer.observe(sentinel)
    return () => observer.disconnect()
  }, [visibleCount, slides.length])

  const visibleSlides = useMemo(() => slides.slice(0, visibleCount), [slides, visibleCount])

  return (
    <>
      <div className="wb-slides-grid">
        {visibleSlides.map((slide, idx) => {
          const url = slide.image_url || slide.url || slide.path || ''
          const stamp = slide.time ?? slide.start
          const label = stamp !== undefined ? `第 ${idx + 1} 张 · ${formatClock(stamp)}` : `第 ${idx + 1} 张`
          return (
            <button
              key={slide.id || idx}
              type="button"
              className="wb-slide-card"
              onClick={() => url && onSelect({url, title: label})}
            >
              {url && <img src={url} alt={label} loading="lazy" decoding="async" />}
              <span>{label}</span>
            </button>
          )
        })}
      </div>
      {visibleCount < slides.length && (
        <div ref={sentinelRef} className="wb-transcript-sentinel">
          <button
            type="button"
            className="wb-transcript-load-more"
            onClick={() => setVisibleCount(prev => Math.min(slides.length, prev + SLIDES_BATCH))}
          >
            加载更多截图（{visibleCount} / {slides.length}）
          </button>
        </div>
      )}
    </>
  )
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
  const {state, rememberCourse, enqueueAction, notify} = useApp()
  const [courseData, setCourseData] = useState<CourseDetailPayload | null>(null)
  const [lessonData, setLessonData] = useState<LessonDetailPayload | null>(null)
  const [loadingCourse, setLoadingCourse] = useState(true)
  const [loadingLesson, setLoadingLesson] = useState(false)
  const [error, setError] = useState('')

  const [catalogOpen, setCatalogOpen] = useState(() =>
    typeof window === 'undefined' ? true : window.innerWidth > 768,
  )
  const [videoPlaybackError, setVideoPlaybackError] = useState(false)
  const [selectedVideoIdx, setSelectedVideoIdx] = useState(0)
  const [captionsEnabled, setCaptionsEnabled] = useState(true)
  const [targetSeekTime, setTargetSeekTime] = useState<number | null>(null)
  const [activeSegmentId, setActiveSegmentId] = useState<string | null>(null)
  const [activeTab, setActiveTab] = useState<LessonTab>('timeline')
  const [timelineSource, setTimelineSource] = useState<'local' | 'platform'>('local')
  const [inspector, setInspector] = useState<SourceInspectorState | null>(null)
  const [lightboxSlide, setLightboxSlide] = useState<{url: string; title: string} | null>(null)
  const videoRef = useRef<HTMLVideoElement>(null)
  const transcriptVideoRef = useRef<HTMLVideoElement>(null)

  const owner = state?.auth.profile?.owner || 'local'

  useEffect(() => {
    rememberCourse(courseId)
  }, [courseId, rememberCourse])

  const loadCourse = useCallback(async () => {
    setLoadingCourse(true)
    setError('')
    try {
      const data = await api<CourseDetailPayload>(`/courses/${encodeURIComponent(courseId)}`)
      setCourseData(data)
      // Auto-select lesson if none in URL
      const last = readStorage<string>(`buaa-last-lesson:${owner}:${courseId}`, '')
      const targetId =
        lessonId ||
        (last && data.lessons.some(l => l.id === last) ? last : undefined) ||
        data.lessons.find(l => l.analysis_at)?.id ||
        data.lessons.find(l => l.has_recording)?.id ||
        data.lessons[0]?.id

      if (targetId && targetId !== lessonId) {
        onNavigate(courseHref(courseId, targetId))
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : '无法加载课程信息')
    } finally {
      setLoadingCourse(false)
    }
  }, [courseId, lessonId, owner, onNavigate])

  useEffect(() => {
    void loadCourse()
  }, [loadCourse])

  const loadLesson = useCallback(async (id: string) => {
    setLoadingLesson(true)
    setInspector(null)
    try {
      const detail = await api<LessonDetailPayload>(`/lessons/${encodeURIComponent(id)}`)
      setLessonData(detail)
      setVideoPlaybackError(false)
      writeStorage(`buaa-last-lesson:${owner}:${courseId}`, id)
    } catch (err) {
      notify(err instanceof Error ? err.message : '无法加载课次详情', 'danger')
    } finally {
      setLoadingLesson(false)
    }
  }, [courseId, owner, notify])

  useEffect(() => {
    if (lessonId) {
      void loadLesson(lessonId)
    } else {
      setLessonData(null)
    }
  }, [lessonId, loadLesson])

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

  // Refresh lesson automatically when an active job for this lesson completes
  const activeJobCount = (state?.jobs ?? []).filter(
    j => j.status === 'queued' || j.status === 'running',
  ).length
  const prevJobCount = useRef(activeJobCount)
  useEffect(() => {
    if (prevJobCount.current > 0 && activeJobCount === 0) {
      void loadCourse()
      if (lessonId) void loadLesson(lessonId)
    }
    prevJobCount.current = activeJobCount
  }, [activeJobCount, loadCourse, loadLesson, lessonId])

  const lesson = lessonData?.lesson
  const materials = lessonData?.materials
  const analysis = lessonData?.analysis
  const slidesPdf = lessonData?.slides_pdf

  const videoStreams = useMemo(() => {
    const raw = (materials?.videos ?? []).filter(v => Boolean(v.url))
    if (raw.length > 0) {
      const sorted = [...raw].sort((a, b) => {
        const aPpt = (a.type || '').toUpperCase().includes('PPT') ? 0 : 1
        const bPpt = (b.type || '').toUpperCase().includes('PPT') ? 0 : 1
        return aPpt - bPpt
      })
      return sorted.map((v, i) => ({
        label: (v.type || '').toUpperCase().includes('PPT')
          ? 'PPT 录屏'
          : i === 0
            ? '课堂回放'
            : '教室画面',
        url: v.url!,
      }))
    }
    const single = materials?.video_url || materials?.ppt_video_url
    return single ? [{label: '课堂回放', url: single}] : []
  }, [materials?.videos, materials?.video_url, materials?.ppt_video_url])

  const activeVideoUrl = videoStreams[selectedVideoIdx]?.url || videoStreams[0]?.url || ''
  const [mountedVideoUrl, setMountedVideoUrl] = useState('')

  useEffect(() => {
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

  const subtitleTrackUrl = useMemo(() => {
    if (!lesson?.id || allSegments.length === 0) return ''
    return `/api/lessons/${encodeURIComponent(lesson.id)}/subtitles.vtt`
  }, [lesson?.id, allSegments.length])

  useEffect(() => {
    if (activeTab === 'video') {
      syncCaptionTrackMode(transcriptVideoRef.current, captionsEnabled)
    } else if (transcriptVideoRef.current && !transcriptVideoRef.current.paused) {
      transcriptVideoRef.current.pause()
    }
  }, [captionsEnabled, activeTab, activeVideoUrl, subtitleTrackUrl])

  const evidenceMap = useMemo(() => {
    const map: Record<string, TranscriptSegment> = {}
    for (const s of allSegments) map[s.id] = s
    if (analysis?.evidence) {
      for (const [k, v] of Object.entries(analysis.evidence)) map[k] = v
    }
    return map
  }, [allSegments, analysis?.evidence])

  const slides = useMemo(() => materials?.slides ?? [], [materials?.slides])
  const sections = analysis?.sections ?? []
  const platformChapters = materials?.platform_chapters ?? []
  const platformSummary = materials?.platform_summary
  const hasLocalTimeline = Boolean(analysis?.timeline_version && sections.length > 0)
  const hasPlatformBrief = Boolean(platformChapters.length > 0 || platformSummary)
  const effectiveSource: 'local' | 'platform' =
    hasLocalTimeline && (timelineSource === 'local' || !hasPlatformBrief)
      ? 'local'
      : hasPlatformBrief
        ? 'platform'
        : 'local'
  const assignments = analysis?.assignments ?? []
  const notices = analysis?.notices ?? []

  const busyLesson = Boolean(
    lessonId &&
    state?.jobs.some(
      j =>
        j.target === lessonId &&
        (j.status === 'queued' || j.status === 'running'),
    ),
  )
  const syncingCourse = Boolean(
    state?.jobs.some(
      j => j.kind === 'course-sync' && j.target === courseId && (j.status === 'queued' || j.status === 'running'),
    ),
  )

  function openSectionSource(sec: TimelineSection) {
    const inRange = allSegments.filter(s => s.start >= sec.start - 1 && s.end <= sec.end + 1)
    const fallback = inRange.length
      ? inRange
      : allSegments.filter(s => s.id === sec.start_id || s.id === sec.end_id)
    setInspector({
      title: sec.title,
      rangeLabel: `${formatClock(sec.start)}–${formatClock(sec.end)}`,
      segments: fallback,
      highlightIds: new Set(fallback.slice(0, 2).map(s => s.id)),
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

  function lessonStatusBadge(item: LessonSummary) {
    if (item.analysis_at || item.has_analysis) return <StatusBadge tone="green">笔记已生成</StatusBadge>
    if (item.has_platform_summary) return <StatusBadge tone="amber">智学摘要</StatusBadge>
    if (item.materials_at || item.has_materials) return <StatusBadge tone="blue">材料已就绪</StatusBadge>
    if (item.has_recording) return <StatusBadge tone="blue">回放可用</StatusBadge>
    return <StatusBadge tone="neutral">尚无回放</StatusBadge>
  }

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
                  className="wb-btn wb-btn-secondary wb-btn-xs"
                  disabled={!state?.auth.logged_in || syncingCourse}
                  onClick={() =>
                    void enqueueAction(`/courses/${encodeURIComponent(courseId)}/sync`, '正在同步课次目录…')
                  }
                >
                  <RefreshCw size={12} className={syncingCourse ? 'wb-spin' : undefined} aria-hidden="true" />
                  <span>同步课次</span>
                </button>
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
          {loadingCourse && !courseData ? (
            Array.from({length: 5}).map((_, i) => <SkeletonBlock key={i} className="h-20 w-full" />)
          ) : (courseData?.lessons ?? []).length === 0 ? (
            <div className="wb-catalog-empty">
              <p>暂无已同步课次</p>
            </div>
          ) : (
            (courseData?.lessons ?? []).map(item => {
              const active = item.id === lessonId
              return (
                <button
                  key={item.id}
                  type="button"
                  className={`wb-catalog-item ${active ? 'is-active' : ''}`}
                  aria-current={active ? 'true' : undefined}
                  onClick={() => {
                    onNavigate(courseHref(courseId, item.id))
                    if (typeof window !== 'undefined' && window.innerWidth <= 768) {
                      setCatalogOpen(false)
                    }
                  }}
                >
                  <strong>{item.title}</strong>
                  {item.brief && <span className="wb-catalog-brief">{item.brief}</span>}
                  <span className="wb-catalog-item-meta">
                    {formatShortDate(item.date)}
                    {item.duration ? ` · ${formatClock(item.duration)}` : ''}
                  </span>
                  <div className="wb-catalog-item-badge">{lessonStatusBadge(item)}</div>
                </button>
              )
            })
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

        {loadingLesson && !lesson ? (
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
              icon={<BookOpen size={28} />}
              title="选择一节课开始学习"
              description="从左侧课次目录选择有回放的课次，阅读时间轴笔记或核对课堂原文。"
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
                  {allSegments.length === 0 ? (
                    <button
                      type="button"
                      className="wb-btn wb-btn-primary"
                      disabled={!state?.auth.logged_in || !lesson.has_recording || busyLesson}
                      onClick={() =>
                        void enqueueAction(
                          `/lessons/${encodeURIComponent(lesson.id)}/materials`,
                          '正在获取课堂材料与字幕…',
                        )
                      }
                    >
                      <Download size={14} aria-hidden="true" />
                      <span>{busyLesson ? '获取中…' : '获取材料'}</span>
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="wb-btn wb-btn-primary"
                      disabled={!state?.model.ready || busyLesson}
                      onClick={() =>
                        void enqueueAction(
                          `/lessons/${encodeURIComponent(lesson.id)}/analyze`,
                          '正在生成课堂时间轴笔记…',
                        )
                      }
                    >
                      <Sparkles size={14} aria-hidden="true" />
                      <span>{busyLesson ? '整理中…' : analysis?.timeline_version ? '重新整理笔记' : '生成时间轴笔记'}</span>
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
                      label: hasLocalTimeline ? '课堂时间轴' : hasPlatformBrief ? '智学课堂速览' : '课堂时间轴',
                      count: (hasLocalTimeline ? sections.length : platformChapters.length) || undefined,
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
                    <a
                      className="wb-btn wb-btn-ghost wb-btn-xs"
                      href={`/api/lessons/${encodeURIComponent(lesson.id)}/transcript.txt`}
                      download
                      onClick={e => {
                        if (typeof window === 'undefined' || window.innerWidth > 768) return
                        const href = `/api/lessons/${encodeURIComponent(lesson.id)}/transcript.txt`
                        e.preventDefault()
                        void shareOrDownloadUrl(
                          href,
                          `${lesson.title || lesson.id}-课堂文本.txt`,
                          'text/plain',
                          `${lesson.course_name} · ${lesson.title}`,
                        ).then(outcome => {
                          if (outcome === 'fallback') window.location.assign(href)
                        })
                      }}
                    >
                      <FileText size={13} aria-hidden="true" />
                      <span>TXT</span>
                    </a>
                  )}
                  {analysis && (
                    <a
                      className="wb-btn wb-btn-ghost wb-btn-xs"
                      href={`/api/lessons/${encodeURIComponent(lesson.id)}/export`}
                      download
                      onClick={e => {
                        if (typeof window === 'undefined' || window.innerWidth > 768) return
                        const href = `/api/lessons/${encodeURIComponent(lesson.id)}/export`
                        e.preventDefault()
                        void shareOrDownloadUrl(
                          href,
                          `${lesson.title || lesson.id}-学习笔记.md`,
                          'text/markdown',
                          `${lesson.course_name} · ${lesson.title}`,
                        ).then(outcome => {
                          if (outcome === 'fallback') window.location.assign(href)
                        })
                      }}
                    >
                      <Download size={13} aria-hidden="true" />
                      <span>Markdown</span>
                    </a>
                  )}
                  {state?.auth.logged_in && lesson.has_recording && allSegments.length > 0 && (
                    <button
                      type="button"
                      className="wb-btn wb-btn-ghost wb-btn-xs"
                      disabled={busyLesson}
                      onClick={() =>
                        void enqueueAction(
                          `/lessons/${encodeURIComponent(lesson.id)}/materials`,
                          '正在刷新课堂材料…',
                        )
                      }
                    >
                      <RefreshCw size={13} aria-hidden="true" />
                      <span>刷新材料</span>
                    </button>
                  )}
                </div>
              </div>
            </header>

            <div className={`wb-stage-scroll ${activeTab === 'transcript' ? 'is-transcript-mode' : ''}`}>
              {/* Tab 1: Lecture Timeline (supports both Local AI Timeline & Zhixue BUAA Smart Brief) */}
              {activeTab === 'timeline' && (
                <div className="wb-timeline-pane">
                  {hasLocalTimeline && hasPlatformBrief && (
                    <div className="wb-source-switch-bar">
                      <span className="wb-source-switch-label">
                        {effectiveSource === 'local'
                          ? '来源：本地精编时间轴'
                          : '来源：智学北航摘要（零模型费用）'}
                      </span>
                      <div className="wb-source-switch-pills" role="group" aria-label="切换时间轴来源">
                        <button
                          type="button"
                          className={`wb-btn wb-btn-xs ${effectiveSource === 'local' ? 'wb-btn-primary' : 'wb-btn-ghost'}`}
                          onClick={() => setTimelineSource('local')}
                        >
                          本地时间轴
                        </button>
                        <button
                          type="button"
                          className={`wb-btn wb-btn-xs ${effectiveSource === 'platform' ? 'wb-btn-primary' : 'wb-btn-ghost'}`}
                          onClick={() => setTimelineSource('platform')}
                        >
                          智学北航摘要
                        </button>
                      </div>
                    </div>
                  )}

                  {platformSummary?.keywords && platformSummary.keywords.length > 0 && (
                    <div className="wb-keywords-bar" aria-label="本讲关键词">
                      <span className="wb-keywords-title">关键词</span>
                      {platformSummary.keywords.map(kw => (
                        <span key={kw} className="wb-keyword-chip">
                          {kw}
                        </span>
                      ))}
                    </div>
                  )}

                  {effectiveSource === 'platform' && hasPlatformBrief ? (
                    <div className="wb-platform-brief">
                      {platformSummary?.overview && (
                        <div className="wb-platform-banner">
                          <p className="wb-platform-overview">{platformSummary.overview}</p>
                        </div>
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
                                            kind: 'chapter',
                                            title: ch.title,
                                            summary: ch.summary,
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
                    </div>
                  ) : !hasLocalTimeline ? (
                    <EmptyState
                      icon={<Sparkles size={26} />}
                      title={allSegments.length ? '尚未生成课堂时间轴' : '先获取本节回放材料'}
                      description={
                        !state?.model.ready && allSegments.length > 0
                          ? '前往「模型与设置」配置学习模型后，即可按讲授顺序整理课堂时间轴。'
                          : allSegments.length > 0
                            ? '生成笔记时会向你配置的模型服务发送课堂文本，可能产生调用费用。'
                            : '获取课堂材料后，若有智学北航课堂摘要将自动直出，无需消耗模型额度。'
                      }
                      action={
                        allSegments.length > 0 ? (
                          state?.model.ready ? (
                            <button
                              type="button"
                              className="wb-btn wb-btn-primary"
                              disabled={busyLesson}
                              onClick={() =>
                                void enqueueAction(
                                  `/lessons/${encodeURIComponent(lesson.id)}/analyze`,
                                  '正在生成课堂时间轴笔记…',
                                )
                              }
                            >
                              <Sparkles size={14} aria-hidden="true" />
                              <span>生成时间轴笔记</span>
                            </button>
                          ) : (
                            <button
                              type="button"
                              className="wb-btn wb-btn-primary"
                              onClick={() => onNavigate('#/settings')}
                            >
                              前往模型与设置
                            </button>
                          )
                        ) : (
                          <button
                            type="button"
                            className="wb-btn wb-btn-primary"
                            disabled={!state?.auth.logged_in || !lesson.has_recording || busyLesson}
                            onClick={() =>
                              void enqueueAction(
                                `/lessons/${encodeURIComponent(lesson.id)}/materials`,
                                '正在获取课堂材料…',
                              )
                            }
                          >
                            <Download size={14} aria-hidden="true" />
                            <span>获取材料</span>
                          </button>
                        )
                      }
                    />
                  ) : (
                    <>
                      {analysis?.timeline_status === 'partial' && (
                        <div className="wb-alert wb-alert-amber">
                          <AlertTriangle size={15} aria-hidden="true" />
                          <span>部分时间段尚未整理完成，可结合原始字幕或回放核对。</span>
                        </div>
                      )}
                      <ol className="wb-tl-feed">
                      {sections.map((sec, idx) => {
                        const isGap = sec.kind === 'gap'
                        const isInspecting =
                          inspector?.rangeLabel === `${formatClock(sec.start)}–${formatClock(sec.end)}`
                        const kpCount = sec.knowledge_points?.length ?? 0
                        const hwCount = sec.assignments?.length ?? 0
                        const noticeCount = sec.notices?.length ?? 0
                        const hasExtras = kpCount + hwCount + noticeCount > 0

                        return (
                          <li
                            key={`${sec.start}-${idx}`}
                            className={`wb-tl-card ${isGap ? 'is-gap' : ''} ${isInspecting ? 'is-active' : ''}`}
                          >
                            <div className="wb-tl-rail" aria-hidden="true">
                              <span className="wb-tl-dot" />
                              {idx < sections.length - 1 && <span className="wb-tl-line" />}
                            </div>

                            <div className="wb-tl-body">
                              <div className="wb-tl-top">
                                <time className="wb-tl-range">
                                  {formatClock(sec.start)}–{formatClock(sec.end)}
                                </time>
                                {!isGap && (
                                  <button
                                    type="button"
                                    className={`wb-cite-pill ${isInspecting ? 'is-active' : ''}`}
                                    onClick={() => openSectionSource(sec)}
                                  >
                                    查看原文
                                  </button>
                                )}
                              </div>

                              <h3>{sec.title}</h3>
                              <p>{sec.summary}</p>

                              {hasExtras && (
                                <details className="wb-tl-details">
                                  <summary>
                                    <ChevronRight size={14} className="wb-tl-chevron" aria-hidden="true" />
                                    <span>
                                      知识点 {kpCount} · 作业 {hwCount} · 事项 {noticeCount}
                                    </span>
                                  </summary>
                                  <div className="wb-tl-details-body">
                                    {kpCount > 0 && (
                                      <div className="wb-tl-sublist">
                                        <h4>知识点</h4>
                                        <ul>
                                          {sec.knowledge_points!.map((item, i) => (
                                            <li key={i}>
                                              <span>{item.text}</span>
                                              {item.evidence_ids?.length ? (
                                                <button
                                                  type="button"
                                                  className="wb-amber-pill"
                                                  onClick={() => openEvidenceSource(item.text, item.evidence_ids)}
                                                >
                                                  原话
                                                </button>
                                              ) : null}
                                            </li>
                                          ))}
                                        </ul>
                                      </div>
                                    )}
                                    {hwCount > 0 && (
                                      <div className="wb-tl-sublist">
                                        <h4>作业</h4>
                                        <ul>
                                          {sec.assignments!.map((item, i) => (
                                            <li key={i}>
                                              <span>
                                                {item.text}
                                                {item.deadline && (
                                                  <em className="wb-deadline-tag">截止：{item.deadline}</em>
                                                )}
                                              </span>
                                              {item.evidence_ids?.length ? (
                                                <button
                                                  type="button"
                                                  className="wb-amber-pill"
                                                  onClick={() => openEvidenceSource(item.text, item.evidence_ids)}
                                                >
                                                  原话
                                                </button>
                                              ) : null}
                                            </li>
                                          ))}
                                        </ul>
                                      </div>
                                    )}
                                    {noticeCount > 0 && (
                                      <div className="wb-tl-sublist">
                                        <h4>重要事项</h4>
                                        <ul>
                                          {sec.notices!.map((item, i) => (
                                            <li key={i}>
                                              <span>{item.text}</span>
                                              {item.evidence_ids?.length ? (
                                                <button
                                                  type="button"
                                                  className="wb-amber-pill"
                                                  onClick={() => openEvidenceSource(item.text, item.evidence_ids)}
                                                >
                                                  原话
                                                </button>
                                              ) : null}
                                            </li>
                                          ))}
                                        </ul>
                                      </div>
                                    )}
                                  </div>
                                </details>
                              )}
                            </div>
                          </li>
                        )
                      })}
                    </ol>
                    </>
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
                        <video
                          key={activeVideoUrl}
                          ref={transcriptVideoRef}
                          src={activeVideoUrl}
                          preload="metadata"
                          controls
                          playsInline
                          onError={() => setVideoPlaybackError(true)}
                          onLoadedMetadata={() => {
                            setVideoPlaybackError(false)
                            const el = transcriptVideoRef.current
                            if (!el) return
                            syncCaptionTrackMode(el, captionsEnabled)
                            if (targetSeekTime !== null) {
                              el.currentTime = targetSeekTime
                              if (activeTab === 'video') {
                                void el.play().catch(() => {})
                              }
                            }
                          }}
                        >
                          {subtitleTrackUrl && (
                            <track
                              key={subtitleTrackUrl}
                              kind="subtitles"
                              srcLang="zh"
                              label="课堂字幕"
                              src={subtitleTrackUrl}
                              default
                              onLoad={() => syncCaptionTrackMode(transcriptVideoRef.current, captionsEnabled)}
                            />
                          )}
                        </video>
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

              {/* Tab 2: Raw Transcript (windowed, memoized full-width list; clicking jumps to video) */}
              {activeTab === 'transcript' && (
                <TranscriptView
                  segments={allSegments}
                  activeSegmentId={activeSegmentId}
                  onJump={jumpTranscriptPlayer}
                />
              )}

              {/* Tab 3: PPT Slides */}
              {activeTab === 'slides' && (
                <div className="wb-slides-pane">
                  <div className="wb-slides-bar">
                    <span className="wb-filter-count">共 {slides.length} 张课件截图</span>
                    <div className="wb-slides-actions">
                      {slidesPdf && (
                        <a
                          className="wb-btn wb-btn-primary wb-btn-sm"
                          href={`/api/lessons/${encodeURIComponent(lesson.id)}/slides/pdf`}
                          download
                        >
                          <Download size={14} aria-hidden="true" />
                          <span>下载去重 PDF · {slidesPdf.slide_count} 页</span>
                        </a>
                      )}
                      <button
                        type="button"
                        className="wb-btn wb-btn-secondary wb-btn-sm"
                        disabled={!slides.length || busyLesson}
                        onClick={() =>
                          void enqueueAction(
                            `/lessons/${encodeURIComponent(lesson.id)}/slides/export`,
                            '正在按画面去重并生成 PDF…',
                          )
                        }
                      >
                        <Images size={14} aria-hidden="true" />
                        <span>{slidesPdf ? '重新导出 PDF' : '导出去重 PDF'}</span>
                      </button>
                    </div>
                  </div>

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
                  {assignments.length === 0 && notices.length === 0 ? (
                    <EmptyState
                      compact
                      icon={<ListChecks size={24} />}
                      title="本节未提取到作业或重要事项"
                    />
                  ) : (
                    <div className="wb-findings-grid">
                      <section className="wb-findings-col">
                        <h3>
                          本节作业 <span className="wb-mono-num">{assignments.length}</span>
                        </h3>
                        {assignments.length === 0 ? (
                          <p className="wb-muted-text">未提取到明确作业。</p>
                        ) : (
                          <ul>
                            {assignments.map((item, idx) => (
                              <li key={idx}>
                                <p>{item.text}</p>
                                <div className="wb-finding-foot">
                                  {item.evidence_ids?.length ? (
                                    <button
                                      type="button"
                                      className="wb-amber-pill"
                                      onClick={() => openEvidenceSource(item.text, item.evidence_ids)}
                                    >
                                      查看原话
                                    </button>
                                  ) : null}
                                  {item.deadline && (
                                    <span className="wb-deadline-tag">截止：{item.deadline}</span>
                                  )}
                                </div>
                              </li>
                            ))}
                          </ul>
                        )}
                      </section>

                      <section className="wb-findings-col">
                        <h3>
                          重要事项 <span className="wb-mono-num">{notices.length}</span>
                        </h3>
                        {notices.length === 0 ? (
                          <p className="wb-muted-text">未提取到重要事项。</p>
                        ) : (
                          <ul>
                            {notices.map((item, idx) => (
                              <li key={idx}>
                                <p>{item.text}</p>
                                {item.evidence_ids?.length ? (
                                  <div className="wb-finding-foot">
                                    <button
                                      type="button"
                                      className="wb-amber-pill"
                                      onClick={() => openEvidenceSource(item.text, item.evidence_ids)}
                                    >
                                      查看原话
                                    </button>
                                  </div>
                                ) : null}
                              </li>
                            ))}
                          </ul>
                        )}
                      </section>
                    </div>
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
                    <video
                      ref={videoRef}
                      src={activeVideoUrl}
                      controls
                      playsInline
                      onError={() => setVideoPlaybackError(true)}
                      onLoadedMetadata={() => {
                        setVideoPlaybackError(false)
                        if (videoRef.current && inspector.startTime !== undefined) {
                          videoRef.current.currentTime = inspector.startTime
                        }
                      }}
                    >
                      {subtitleTrackUrl && (
                        <track
                          kind="subtitles"
                          srcLang="zh"
                          label="课堂字幕"
                          src={subtitleTrackUrl}
                          default
                        />
                      )}
                    </video>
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

      {/* Slide Lightbox */}
      <AnimatePresence>
        {lightboxSlide && (
          <>
            <motion.div
              className="wb-cmd-backdrop"
              initial={{opacity: 0}}
              animate={{opacity: 1}}
              exit={{opacity: 0}}
              onClick={() => setLightboxSlide(null)}
            />
            <motion.div
              role="dialog"
              aria-modal="true"
              aria-label={lightboxSlide.title}
              className="wb-slide-lightbox"
              initial={{opacity: 0, scale: 0.96}}
              animate={{opacity: 1, scale: 1}}
              exit={{opacity: 0, scale: 0.96}}
            >
              <div className="wb-slide-lightbox-bar">
                <span>{lightboxSlide.title}</span>
                <button
                  type="button"
                  className="wb-icon-btn"
                  onClick={() => setLightboxSlide(null)}
                  aria-label="关闭大图"
                >
                  <X size={16} />
                </button>
              </div>
              <img src={lightboxSlide.url} alt={lightboxSlide.title} />
            </motion.div>
          </>
        )}
      </AnimatePresence>
    </div>
  )
}
