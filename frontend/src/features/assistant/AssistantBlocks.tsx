import {useState} from 'react'
import {
  ArrowUpRight,
  BookOpen,
  CalendarClock,
  ChevronDown,
  ChevronRight,
  ChevronsUpDown,
  Eye,
  EyeOff,
  Images,
  ListTree,
  MessageSquarePlus,
  Play,
  Quote as QuoteIcon,
  Sparkles,
} from 'lucide-react'
import {api} from '@/app/api'
import {Checkbox} from '@/shared/ui/checkbox'
import {formatClock} from '@/shared/lib/format'
import type {
  AssistantCitation,
  AssistantUIBlock,
  TranscriptSegment,
  UICourseMapBlock,
  UIDeadlineListBlock,
  UILessonOutlineBlock,
  UIProseBlock,
  UIQuizCardBlock,
  UISlideDeckBlock,
  UITranscriptClipBlock,
} from '@/app/types'

export interface AssistantBlocksCallbacks {
  turnId: string
  citations: Record<string, AssistantCitation>
  activeCitationId?: string
  courseId?: string
  formatBadge: (cite: AssistantCitation) => string
  onSelectCitation: (cite: AssistantCitation) => void
  onOpenLightbox: (slide: {url: string; title: string}) => void
  onAskRange: (lessonId: string, start: number, end: number, promptHint?: string) => void
  onSwitchLessonScope: (lessonId: string) => void
  onJumpToLesson: (courseId: string, lessonId: string, start?: number | null) => void
  onToggleTask: (taskId: string, done: boolean) => Promise<void>
  onRevealPractice: (recordId: string) => Promise<void>
}

function CitationPills({
  evidenceIds,
  citations,
  activeCitationId,
  formatBadge,
  onSelectCitation,
}: {
  evidenceIds?: string[]
  citations: Record<string, AssistantCitation>
  activeCitationId?: string
  formatBadge: (cite: AssistantCitation) => string
  onSelectCitation: (cite: AssistantCitation) => void
}) {
  const cites = (evidenceIds ?? [])
    .map(id => citations[id])
    .filter((c): c is AssistantCitation => Boolean(c))
  if (!cites.length) return null
  return (
    <div className="wb-answer-cites">
      {cites.map(cite => (
        <button
          key={cite.id}
          type="button"
          className={`wb-amber-pill ${activeCitationId === cite.id ? 'is-active' : ''}`}
          onClick={() => onSelectCitation(cite)}
        >
          {formatBadge(cite)}
        </button>
      ))}
    </div>
  )
}

function ProseBlockView({
  block,
  cb,
}: {
  block: UIProseBlock
  cb: AssistantBlocksCallbacks
}) {
  return (
    <div className="wb-ui-prose">
      {block.sections.map((sec, idx) => (
        <div key={idx} className="wb-answer-block">
          <p>{sec.text}</p>
          <CitationPills
            evidenceIds={sec.evidence_ids}
            citations={cb.citations}
            activeCitationId={cb.activeCitationId}
            formatBadge={cb.formatBadge}
            onSelectCitation={cb.onSelectCitation}
          />
        </div>
      ))}
    </div>
  )
}

function LessonOutlineBlockView({
  block,
  cb,
}: {
  block: UILessonOutlineBlock
  cb: AssistantBlocksCallbacks
}) {
  const defaultOpen = new Set(
    block.items.length <= 4
      ? block.items.map(item => item.index)
      : block.items.slice(0, 2).map(item => item.index),
  )
  const [expanded, setExpanded] = useState<Set<number>>(defaultOpen)
  const allOpen = block.items.length > 0 && expanded.size === block.items.length

  function toggleItem(index: number) {
    setExpanded(prev => {
      const next = new Set(prev)
      if (next.has(index)) next.delete(index)
      else next.add(index)
      return next
    })
  }

  function toggleAll() {
    if (allOpen) {
      setExpanded(new Set())
    } else {
      setExpanded(new Set(block.items.map(item => item.index)))
    }
  }

  const resolvedCourseId = block.course_id || cb.courseId

  return (
    <section className="wb-ui-section wb-ui-outline" aria-label="课堂目录提纲">
      <header className="wb-ui-head">
        <div className="wb-ui-title-row">
          <ListTree size={14} className="wb-ui-head-icon" aria-hidden="true" />
          <strong>{block.title}</strong>
          {block.source_label && <span className="wb-ui-meta-dot">{block.source_label}</span>}
          <span className="wb-ui-count">{block.items.length} 节</span>
        </div>
        <button type="button" className="wb-ui-ghost-action" onClick={toggleAll}>
          <ChevronsUpDown size={13} aria-hidden="true" />
          <span>{allOpen ? '收起' : '全部展开'}</span>
        </button>
      </header>

      {block.overview && <p className="wb-ui-outline-overview">{block.overview}</p>}

      {block.keywords && block.keywords.length > 0 && (
        <div className="wb-ui-keywords">
          {block.keywords.map(word => (
            <span key={word} className="wb-ui-keyword">
              #{word}
            </span>
          ))}
        </div>
      )}

      <ol className="wb-toc-list">
        {block.items.map(item => {
          const isOpen = expanded.has(item.index)
          const firstCite = item.evidence_ids
            .map(id => cb.citations[id])
            .find((c): c is AssistantCitation => Boolean(c))
          const hasRange = item.start != null && item.end != null && item.end > item.start
          const askStart = item.start ?? 0
          const askEnd = hasRange
            ? item.end!
            : Math.min(block.duration ?? askStart + 180, askStart + 180)

          return (
            <li key={item.index} className={`wb-toc-item ${isOpen ? 'is-open' : ''}`}>
              <button
                type="button"
                className="wb-toc-trigger"
                aria-expanded={isOpen}
                onClick={() => toggleItem(item.index)}
              >
                <span className="wb-toc-time-col">
                  {item.start != null ? formatClock(item.start) : String(item.index).padStart(2, '0')}
                </span>
                <span className="wb-toc-heading">{item.title}</span>
                {item.end != null && item.start != null && item.end > item.start && (
                  <time className="wb-toc-duration">
                    {formatClock(item.start)}–{formatClock(item.end)}
                  </time>
                )}
                {isOpen ? (
                  <ChevronDown size={14} className="wb-toc-chevron" aria-hidden="true" />
                ) : (
                  <ChevronRight size={14} className="wb-toc-chevron" aria-hidden="true" />
                )}
              </button>

              {isOpen && (
                <div className="wb-toc-body">
                  <div className="wb-toc-content">
                    <p>{item.summary}</p>
                    <div className="wb-toc-actions">
                      {item.start != null && (
                        <button
                          type="button"
                          className="wb-ui-text-action"
                          onClick={() => cb.onAskRange(block.lesson_id, askStart, askEnd, item.title)}
                        >
                          <MessageSquarePlus size={12} aria-hidden="true" />
                          <span>追问本节</span>
                        </button>
                      )}
                      {resolvedCourseId && item.start != null && (
                        <button
                          type="button"
                          className="wb-ui-text-action"
                          onClick={() => cb.onJumpToLesson(resolvedCourseId, block.lesson_id, item.start)}
                        >
                          <Play size={12} aria-hidden="true" />
                          <span>回放</span>
                        </button>
                      )}
                      {firstCite && (
                        <button
                          type="button"
                          className={`wb-ui-text-action ${cb.activeCitationId === firstCite.id ? 'is-active' : ''}`}
                          onClick={() => cb.onSelectCitation(firstCite)}
                        >
                          <span>核对出处</span>
                        </button>
                      )}
                    </div>
                  </div>

                  {item.slide_image && (
                    <button
                      type="button"
                      className="wb-toc-thumb"
                      onClick={() =>
                        cb.onOpenLightbox({
                          url: item.slide_image!,
                          title: `${item.title}${item.slide_time != null ? ` · ${formatClock(item.slide_time)}` : ''}`,
                        })
                      }
                      aria-label={`查看大图：${item.title}`}
                    >
                      <img src={item.slide_image} alt={item.title} loading="lazy" />
                      {item.slide_time != null && <span>{formatClock(item.slide_time)}</span>}
                    </button>
                  )}
                </div>
              )}
            </li>
          )
        })}
      </ol>
    </section>
  )
}

function SlideDeckBlockView({
  block,
  cb,
}: {
  block: UISlideDeckBlock
  cb: AssistantBlocksCallbacks
}) {
  return (
    <section className="wb-ui-section wb-ui-slides" aria-label={block.title}>
      <header className="wb-ui-head">
        <div className="wb-ui-title-row">
          <Images size={14} className="wb-ui-head-icon" aria-hidden="true" />
          <strong>{block.title}</strong>
          <span className="wb-ui-count">{block.items.length} 页</span>
        </div>
      </header>

      <div className={`wb-ui-slide-grid ${block.compare_mode ? 'is-compare' : ''}`}>
        {block.items.map(item => {
          const cite = cb.citations[item.evidence_id]
          const resolvedCourseId = item.course_id || cb.courseId
          const askStart = item.start ?? 0
          const askEnd = item.end != null && item.end > askStart ? item.end : askStart + 90

          return (
            <figure key={item.evidence_id} className="wb-ui-slide-card">
              {item.image ? (
                <button
                  type="button"
                  className="wb-ui-slide-media"
                  onClick={() =>
                    cb.onOpenLightbox({
                      url: item.image!,
                      title: `${item.lesson_title ? `${item.lesson_title} · ` : ''}${item.label}`,
                    })
                  }
                  aria-label={`放大查看 ${item.label}`}
                >
                  <img src={item.image} alt={item.label} loading="lazy" />
                  <span className="wb-ui-slide-badge">
                    {item.nearby ? '前一页' : item.label}
                    {item.start != null ? ` · ${formatClock(item.start)}` : ''}
                  </span>
                </button>
              ) : (
                <div className="wb-ui-slide-ocr-box">
                  <span className="wb-ui-slide-badge-inline">
                    {item.nearby ? '前一页' : item.label}
                    {item.start != null ? ` · ${formatClock(item.start)}` : ''}
                  </span>
                  <p>{item.ocr_text || item.caption}</p>
                </div>
              )}

              <figcaption className="wb-ui-slide-foot">
                <span className="wb-ui-slide-caption">
                  {item.caption || item.label}
                </span>
                <div className="wb-ui-slide-actions">
                  {item.lesson_id && item.start != null && (
                    <button
                      type="button"
                      className="wb-ui-text-action"
                      onClick={() => cb.onAskRange(item.lesson_id, askStart, askEnd, item.label)}
                    >
                      <MessageSquarePlus size={12} aria-hidden="true" />
                      <span>追问</span>
                    </button>
                  )}
                  {resolvedCourseId && item.lesson_id && item.start != null && (
                    <button
                      type="button"
                      className="wb-ui-text-action"
                      onClick={() => cb.onJumpToLesson(resolvedCourseId, item.lesson_id, item.start)}
                    >
                      <Play size={12} aria-hidden="true" />
                      <span>回放</span>
                    </button>
                  )}
                  {cite && (
                    <button
                      type="button"
                      className={`wb-ui-text-action ${cb.activeCitationId === cite.id ? 'is-active' : ''}`}
                      onClick={() => cb.onSelectCitation(cite)}
                    >
                      <span>核对</span>
                    </button>
                  )}
                </div>
              </figcaption>
            </figure>
          )
        })}
      </div>
    </section>
  )
}

function HighlightedQuote({text, highlight}: {text: string; highlight?: string}) {
  if (!highlight) return <>{text}</>
  const idx = text.indexOf(highlight)
  if (idx < 0) return <>{text}</>
  return (
    <>
      {text.slice(0, idx)}
      <mark className="wb-ui-mark">{highlight}</mark>
      {text.slice(idx + highlight.length)}
    </>
  )
}

function TranscriptClipBlockView({
  block,
  cb,
}: {
  block: UITranscriptClipBlock
  cb: AssistantBlocksCallbacks
}) {
  const [contextMap, setContextMap] = useState<
    Record<string, {open: boolean; loading: boolean; segments: TranscriptSegment[]}>
  >({})

  async function toggleContext(
    eid: string,
    lessonId: string,
    start?: number | null,
    end?: number | null,
  ) {
    const existing = contextMap[eid]
    if (existing?.segments.length) {
      setContextMap(prev => ({
        ...prev,
        [eid]: {...existing, open: !existing.open},
      }))
      return
    }
    if (!lessonId || start == null) return
    setContextMap(prev => ({
      ...prev,
      [eid]: {open: true, loading: true, segments: []},
    }))
    try {
      const params = new URLSearchParams({
        lesson_id: lessonId,
        start: String(start),
        pad: '30',
      })
      if (end != null && end > start) params.set('end', String(end))
      const res = await api<{segments: TranscriptSegment[]}>(
        `/assistant/transcript-context?${params.toString()}`,
      )
      setContextMap(prev => ({
        ...prev,
        [eid]: {open: true, loading: false, segments: res.segments ?? []},
      }))
    } catch {
      setContextMap(prev => ({
        ...prev,
        [eid]: {open: false, loading: false, segments: []},
      }))
    }
  }

  return (
    <section className="wb-ui-section wb-ui-clips" aria-label={block.title}>
      <div className="wb-clip-list">
        {block.items.map(item => {
          const ctx = contextMap[item.evidence_id]
          const resolvedCourseId = item.course_id || cb.courseId
          const cite = cb.citations[item.evidence_id]

          return (
            <article key={item.evidence_id} className="wb-clip-card">
              <div className="wb-clip-head">
                <div className="wb-clip-meta">
                  <QuoteIcon size={12} className="wb-clip-icon" aria-hidden="true" />
                  {item.start != null && (
                    <time className="wb-toc-time">
                      {formatClock(item.start)}
                      {item.end != null && item.end > item.start ? `–${formatClock(item.end)}` : ''}
                    </time>
                  )}
                  {item.lesson_title && <span className="wb-clip-lesson">{item.lesson_title}</span>}
                </div>
                <div className="wb-clip-actions">
                  {item.lesson_id && item.start != null && (
                    <button
                      type="button"
                      className="wb-ui-text-action"
                      disabled={ctx?.loading}
                      onClick={() => void toggleContext(item.evidence_id, item.lesson_id, item.start, item.end)}
                    >
                      <span>{ctx?.loading ? '读取中…' : ctx?.open ? '收起上下文' : '前后原话'}</span>
                    </button>
                  )}
                  {resolvedCourseId && item.lesson_id && item.start != null && (
                    <button
                      type="button"
                      className="wb-ui-text-action"
                      onClick={() => cb.onJumpToLesson(resolvedCourseId, item.lesson_id, item.start)}
                    >
                      <Play size={12} aria-hidden="true" />
                      <span>回放</span>
                    </button>
                  )}
                  {cite && (
                    <button
                      type="button"
                      className={`wb-ui-text-action ${cb.activeCitationId === cite.id ? 'is-active' : ''}`}
                      onClick={() => cb.onSelectCitation(cite)}
                    >
                      <span>出处</span>
                    </button>
                  )}
                </div>
              </div>

              <div className="wb-clip-body">
                <blockquote className="wb-clip-quote">
                  <HighlightedQuote text={item.text} highlight={item.highlight} />
                </blockquote>
                {item.slide_image && (
                  <button
                    type="button"
                    className="wb-toc-thumb wb-clip-thumb"
                    onClick={() =>
                      cb.onOpenLightbox({
                        url: item.slide_image!,
                        title: `${item.lesson_title || '课堂'} · ${item.start != null ? formatClock(item.start) : ''}`,
                      })
                    }
                    aria-label="查看当时 PPT 画面"
                  >
                    <img src={item.slide_image} alt="对应 PPT 画面" loading="lazy" />
                  </button>
                )}
              </div>

              {ctx?.open && ctx.segments.length > 0 && (
                <div className="wb-clip-context">
                  {ctx.segments.map(seg => {
                    const isAnchor =
                      item.start != null &&
                      Math.abs(seg.start - item.start) <= 1.5
                    return (
                      <div key={seg.id} className={`wb-clip-ctx-row ${isAnchor ? 'is-anchor' : ''}`}>
                        <time>{formatClock(seg.start)}</time>
                        <span>{seg.text}</span>
                      </div>
                    )
                  })}
                </div>
              )}
            </article>
          )
        })}
      </div>
    </section>
  )
}

function CourseMapBlockView({
  block,
  cb,
}: {
  block: UICourseMapBlock
  cb: AssistantBlocksCallbacks
}) {
  const resolvedCourseId = block.course_id || cb.courseId

  return (
    <section className="wb-ui-section wb-ui-coursemap" aria-label="课程知识地图">
      <header className="wb-ui-head">
        <div className="wb-ui-title-row">
          <BookOpen size={14} className="wb-ui-head-icon" aria-hidden="true" />
          <strong>{block.course}</strong>
          <span className="wb-ui-count">{block.items.length} 讲</span>
        </div>
      </header>

      <ol className="wb-cmap-list">
        {block.items.map((item, idx) => (
          <li key={item.lesson_id} className="wb-cmap-item">
            <div className="wb-cmap-rail" aria-hidden="true">
              <span className="wb-cmap-dot" />
              {idx < block.items.length - 1 && <span className="wb-cmap-line" />}
            </div>
            <div className="wb-cmap-body">
              <div className="wb-cmap-head">
                <div className="wb-cmap-title-wrap">
                  <strong>{item.title}</strong>
                  {item.date && <span className="wb-cmap-date">{item.date}</span>}
                </div>
                <div className="wb-cmap-actions">
                  <button
                    type="button"
                    className="wb-ui-text-action"
                    onClick={() => cb.onSwitchLessonScope(item.lesson_id)}
                  >
                    <MessageSquarePlus size={12} aria-hidden="true" />
                    <span>问这一讲</span>
                  </button>
                  {resolvedCourseId && (
                    <button
                      type="button"
                      className="wb-ui-text-action"
                      onClick={() => cb.onJumpToLesson(resolvedCourseId, item.lesson_id, item.start)}
                    >
                      <span>打开</span>
                      <ArrowUpRight size={12} aria-hidden="true" />
                    </button>
                  )}
                </div>
              </div>
              {item.summary && <p className="wb-cmap-summary">{item.summary}</p>}
              {item.keywords && item.keywords.length > 0 && (
                <div className="wb-ui-keywords">
                  {item.keywords.map(word => (
                    <span key={word} className="wb-ui-keyword">
                      #{word}
                    </span>
                  ))}
                </div>
              )}
              <CitationPills
                evidenceIds={item.evidence_ids}
                citations={cb.citations}
                activeCitationId={cb.activeCitationId}
                formatBadge={cb.formatBadge}
                onSelectCitation={cb.onSelectCitation}
              />
            </div>
          </li>
        ))}
      </ol>
    </section>
  )
}

function DeadlineListBlockView({
  block,
  cb,
}: {
  block: UIDeadlineListBlock
  cb: AssistantBlocksCallbacks
}) {
  const [doneState, setDoneState] = useState<Record<string, boolean>>(() => {
    const init: Record<string, boolean> = {}
    for (const item of block.items) {
      if (item.task_id) init[item.task_id] = Boolean(item.done)
    }
    return init
  })
  const [busyId, setBusyId] = useState<string | null>(null)

  async function handleToggle(taskId: string, nextDone: boolean) {
    setBusyId(taskId)
    setDoneState(prev => ({...prev, [taskId]: nextDone}))
    try {
      await cb.onToggleTask(taskId, nextDone)
    } catch {
      setDoneState(prev => ({...prev, [taskId]: !nextDone}))
    } finally {
      setBusyId(null)
    }
  }

  return (
    <section className="wb-ui-section wb-ui-deadlines" aria-label={block.title}>
      <header className="wb-ui-head">
        <div className="wb-ui-title-row">
          <CalendarClock size={14} className="wb-ui-head-icon" aria-hidden="true" />
          <strong>{block.title}</strong>
          <span className="wb-ui-count">{block.items.length} 项</span>
        </div>
      </header>

      <ul className="wb-deadline-list">
        {block.items.map(item => {
          const isDone = item.task_id ? Boolean(doneState[item.task_id]) : Boolean(item.done)
          const cite = cb.citations[item.evidence_id]
          return (
            <li key={item.evidence_id} className={`wb-deadline-row ${isDone ? 'is-done' : ''}`}>
              <div className="wb-deadline-lead">
                {item.kind === 'assignment' && item.task_id ? (
                  <Checkbox
                    checked={isDone}
                    disabled={busyId === item.task_id}
                    onCheckedChange={val => void handleToggle(item.task_id!, Boolean(val))}
                    aria-label={`标记完成：${item.text}`}
                  />
                ) : (
                  <span
                    className={`wb-deadline-dot ${item.kind === 'notice' ? 'is-notice' : ''}`}
                    aria-hidden="true"
                  />
                )}
              </div>
              <div className="wb-deadline-main">
                <p className="wb-deadline-text">{item.text}</p>
                <div className="wb-deadline-meta">
                  {item.lesson_title && <span>{item.lesson_title}</span>}
                  {cite && (
                    <button
                      type="button"
                      className="wb-ui-inline-link"
                      onClick={() => cb.onSelectCitation(cite)}
                    >
                      出处
                    </button>
                  )}
                </div>
              </div>
              {item.deadline && <span className="wb-deadline-due">{item.deadline}</span>}
            </li>
          )
        })}
      </ul>
    </section>
  )
}

function QuizCardBlockView({
  block,
  cb,
}: {
  block: UIQuizCardBlock
  cb: AssistantBlocksCallbacks
}) {
  const [revealedSet, setRevealedSet] = useState<Set<number>>(
    () => new Set(block.items.filter(item => item.revealed).map(item => item.index)),
  )
  const [revealingServer, setRevealingServer] = useState(false)

  const allShown =
    !block.hidden_on_server && block.items.length > 0 && revealedSet.size === block.items.length

  function toggleOne(index: number) {
    setRevealedSet(prev => {
      const next = new Set(prev)
      if (next.has(index)) next.delete(index)
      else next.add(index)
      return next
    })
  }

  function toggleAllLocal() {
    if (allShown) setRevealedSet(new Set())
    else setRevealedSet(new Set(block.items.map(item => item.index)))
  }

  async function handleServerReveal() {
    setRevealingServer(true)
    try {
      await cb.onRevealPractice(block.record_id)
    } finally {
      setRevealingServer(false)
    }
  }

  return (
    <section className="wb-ui-section wb-ui-quiz" aria-label="课堂自测练习">
      <header className="wb-ui-head">
        <div className="wb-ui-title-row">
          <Sparkles size={14} className="wb-ui-head-icon" aria-hidden="true" />
          <strong>课堂自测</strong>
          <span className="wb-ui-count">{block.items.length} 题</span>
        </div>
        {block.hidden_on_server ? (
          <button
            type="button"
            className="wb-ui-pill-primary"
            disabled={revealingServer}
            onClick={() => void handleServerReveal()}
          >
            <Eye size={13} aria-hidden="true" />
            <span>{revealingServer ? '读取中…' : '揭晓参考答案'}</span>
          </button>
        ) : (
          <button type="button" className="wb-ui-ghost-action" onClick={toggleAllLocal}>
            {allShown ? <EyeOff size={13} aria-hidden="true" /> : <Eye size={13} aria-hidden="true" />}
            <span>{allShown ? '隐藏全部' : '展开全部'}</span>
          </button>
        )}
      </header>

      <ol className="wb-quiz-list">
        {block.items.map(item => {
          const isOpen = !block.hidden_on_server && revealedSet.has(item.index)
          return (
            <li key={item.index} className="wb-quiz-item">
              <div className="wb-quiz-q-row">
                <span className="wb-quiz-num">{String(item.index).padStart(2, '0')}</span>
                <div className="wb-quiz-body">
                  <p className="wb-quiz-question">{item.question}</p>
                  {!block.hidden_on_server && item.answer && (
                    <button
                      type="button"
                      className="wb-ui-text-action wb-quiz-toggle"
                      aria-expanded={isOpen}
                      onClick={() => toggleOne(item.index)}
                    >
                      {isOpen ? <EyeOff size={12} aria-hidden="true" /> : <Eye size={12} aria-hidden="true" />}
                      <span>{isOpen ? '收起解析' : '查看解析'}</span>
                    </button>
                  )}
                  {isOpen && item.answer && (
                    <div className="wb-quiz-answer">
                      <p>{item.answer}</p>
                      <CitationPills
                        evidenceIds={item.evidence_ids}
                        citations={cb.citations}
                        activeCitationId={cb.activeCitationId}
                        formatBadge={cb.formatBadge}
                        onSelectCitation={cb.onSelectCitation}
                      />
                    </div>
                  )}
                </div>
              </div>
            </li>
          )
        })}
      </ol>
    </section>
  )
}

export function AssistantBlocks({
  blocks,
  callbacks,
}: {
  blocks: AssistantUIBlock[]
  callbacks: AssistantBlocksCallbacks
}) {
  return (
    <div className="wb-ui-blocks">
      {blocks.map(block => {
        switch (block.type) {
          case 'prose':
            return <ProseBlockView key={block.id} block={block} cb={callbacks} />
          case 'lesson_outline':
            return <LessonOutlineBlockView key={block.id} block={block} cb={callbacks} />
          case 'slide_deck':
            return <SlideDeckBlockView key={block.id} block={block} cb={callbacks} />
          case 'transcript_clip':
            return <TranscriptClipBlockView key={block.id} block={block} cb={callbacks} />
          case 'course_map':
            return <CourseMapBlockView key={block.id} block={block} cb={callbacks} />
          case 'deadline_list':
            return <DeadlineListBlockView key={block.id} block={block} cb={callbacks} />
          case 'quiz_card':
            return <QuizCardBlockView key={block.id} block={block} cb={callbacks} />
          default:
            return null
        }
      })}
    </div>
  )
}
