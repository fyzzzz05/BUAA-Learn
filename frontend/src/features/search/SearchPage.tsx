import {useCallback, useEffect, useMemo, useRef, useState, type ReactNode} from 'react'
import {
  ArrowUpRight,
  Bookmark,
  ChevronDown,
  ChevronRight,
  Clock,
  FileText,
  History,
  Image as ImageIcon,
  Play,
  Search,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react'
import {api} from '@/app/api'
import {courseHref, packHref, searchHref} from '@/app/router'
import {useApp} from '@/app/store'
import type {
  BookmarkItem,
  SearchCoverage,
  SearchHit,
  SearchMaterialType,
  SearchResponse,
} from '@/app/types'
import {formatClock} from '@/shared/lib/format'
import {SearchSelect, type SelectOption} from '@/shared/ui/search-select'
import {
  EmptyState,
  PageHeader,
  SegmentedTabs,
  SkeletonBlock,
  StatusBadge,
} from '@/shared/ui/workbench'

type ViewTab = 'results' | 'bookmarks'
type MaterialFilter = 'all' | SearchMaterialType

const MATERIAL_LABELS: Record<SearchMaterialType, string> = {
  transcript: '课堂原话',
  summary: '智学摘要',
  note: '学习笔记',
}

function escapeRegExp(str: string): string {
  return str.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

function renderHighlighted(text: string, terms: string[]): ReactNode {
  const clean = terms.map(t => t.trim()).filter(Boolean)
  if (clean.length === 0 || !text) return text
  const pattern = new RegExp(`(${clean.map(escapeRegExp).join('|')})`, 'gi')
  const parts = text.split(pattern)
  return parts.map((part, idx) =>
    idx % 2 === 1 ? (
      <mark key={idx} className="wb-search-mark">
        {part}
      </mark>
    ) : (
      part
    ),
  )
}

export function SearchPage({
  initialQuery,
  onNavigate,
}: {
  initialQuery?: string
  onNavigate: (href: string) => void
}) {
  const {state, notify} = useApp()
  const inputRef = useRef<HTMLInputElement>(null)
  const [view, setView] = useState<ViewTab>('results')
  const [inputValue, setInputValue] = useState(initialQuery || '')
  const [committedQuery, setCommittedQuery] = useState(initialQuery || '')
  const [courseId, setCourseId] = useState('all')
  const [materialType, setMaterialType] = useState<MaterialFilter>('all')
  const [dateFrom, setDateFrom] = useState('')
  const [dateTo, setDateTo] = useState('')
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')
  const [data, setData] = useState<SearchResponse | null>(null)
  const [bookmarks, setBookmarks] = useState<BookmarkItem[]>([])
  const [coverageOpen, setCoverageOpen] = useState(false)
  const [previewSlide, setPreviewSlide] = useState<{url: string; title: string; time?: number} | null>(null)

  useEffect(() => {
    if (initialQuery !== undefined) {
      setInputValue(initialQuery)
      setCommittedQuery(initialQuery)
      setView('results')
    }
  }, [initialQuery])

  useEffect(() => {
    requestAnimationFrame(() => inputRef.current?.focus())
  }, [])

  const courseOptions = useMemo<SelectOption[]>(() => {
    const courses = state?.courses ?? []
    return [
      {value: 'all', label: '全部课程'},
      ...courses.map(c => ({
        value: c.id,
        label: c.name,
        description: c.teachers || undefined,
      })),
    ]
  }, [state?.courses])

  const loadBookmarks = useCallback(async () => {
    try {
      const res = await api<{bookmarks: BookmarkItem[]}>('/bookmarks')
      setBookmarks(res.bookmarks || [])
    } catch {
      // Ignore if offline or uninitialized
    }
  }, [])

  const runSearch = useCallback(
    async (q: string, recordHistory = true) => {
      setLoading(true)
      setError('')
      try {
        const params = new URLSearchParams()
        if (q.trim()) params.set('q', q.trim())
        if (courseId !== 'all') params.set('course_id', courseId)
        if (materialType !== 'all') params.set('material_type', materialType)
        if (dateFrom) params.set('date_from', dateFrom)
        if (dateTo) params.set('date_to', dateTo)
        if (!recordHistory) params.set('record_history', 'false')
        const res = await api<SearchResponse>(`/search?${params.toString()}`)
        setData(res)
      } catch (err) {
        setError(err instanceof Error ? err.message : '搜索失败')
      } finally {
        setLoading(false)
      }
    },
    [courseId, materialType, dateFrom, dateTo],
  )

  useEffect(() => {
    void loadBookmarks()
  }, [loadBookmarks])

  useEffect(() => {
    void runSearch(committedQuery, Boolean(committedQuery.trim()))
  }, [committedQuery, runSearch])

  const submitQuery = useCallback(
    (next: string) => {
      const trimmed = next.trim()
      setInputValue(trimmed)
      setCommittedQuery(trimmed)
      setView('results')
      const target = searchHref(trimmed)
      if (window.location.hash !== target) {
        window.history.replaceState(null, '', target)
      }
    },
    [],
  )

  const handleToggleBookmark = useCallback(
    async (hit: SearchHit) => {
      try {
        if (hit.bookmarked) {
          await api(`/bookmarks/${encodeURIComponent(hit.id)}`, {method: 'DELETE'})
          setData(prev =>
            prev
              ? {...prev, hits: prev.hits.map(h => (h.id === hit.id ? {...h, bookmarked: false} : h))}
              : prev,
          )
          setBookmarks(prev => prev.filter(b => b.id !== hit.id))
          notify('已取消收藏', 'default')
        } else {
          const res = await api<{bookmarked: boolean; bookmark: BookmarkItem}>('/bookmarks', {
            method: 'POST',
            body: JSON.stringify({
              id: hit.id,
              course_id: hit.course_id,
              course_name: hit.course_name,
              lesson_id: hit.lesson_id,
              lesson_title: hit.lesson_title,
              lesson_date: hit.lesson_date,
              material_type: hit.material_type,
              start: hit.start,
              end: hit.end,
              text: hit.text,
              context_before: hit.context_before,
              context_after: hit.context_after,
              nearby_slide: hit.nearby_slide,
            }),
          })
          setData(prev =>
            prev
              ? {...prev, hits: prev.hits.map(h => (h.id === hit.id ? {...h, bookmarked: true} : h))}
              : prev,
          )
          setBookmarks(prev => [res.bookmark, ...prev.filter(b => b.id !== hit.id)])
          notify('已收藏该片段', 'success')
        }
      } catch (err) {
        notify(err instanceof Error ? err.message : '操作收藏失败', 'danger')
      }
    },
    [notify],
  )

  const handleRemoveBookmark = useCallback(
    async (id: string) => {
      try {
        await api(`/bookmarks/${encodeURIComponent(id)}`, {method: 'DELETE'})
        setBookmarks(prev => prev.filter(b => b.id !== id))
        setData(prev =>
          prev
            ? {...prev, hits: prev.hits.map(h => (h.id === id ? {...h, bookmarked: false} : h))}
            : prev,
        )
        notify('已移除收藏', 'default')
      } catch (err) {
        notify(err instanceof Error ? err.message : '移除收藏失败', 'danger')
      }
    },
    [notify],
  )

  const handleDeleteHistory = useCallback(
    async (term?: string) => {
      try {
        const suffix = term ? `?q=${encodeURIComponent(term)}` : ''
        const res = await api<{history: string[]; frequent: {query: string; count: number}[]}>(
          `/search/history${suffix}`,
          {method: 'DELETE'},
        )
        setData(prev => (prev ? {...prev, history: res.history, frequent: res.frequent} : prev))
      } catch (err) {
        notify(err instanceof Error ? err.message : '清除搜索历史失败', 'danger')
      }
    },
    [notify],
  )

  const coverage: SearchCoverage | undefined = data?.coverage
  const unfetchedCourses = coverage?.unfetched_courses ?? []
  const hasFilters = courseId !== 'all' || materialType !== 'all' || Boolean(dateFrom || dateTo)

  return (
    <div className="wb-page wb-search-page">
      <PageHeader
        title="全学期搜索"
        meta={
          <div className="wb-search-header-meta">
            <StatusBadge tone="green">本地 FTS5 · 无需 API Key</StatusBadge>
            <SegmentedTabs<ViewTab>
              id="search-view-tabs"
              value={view}
              onChange={setView}
              ariaLabel="搜索与收藏切换"
              options={[
                {value: 'results', label: '搜索', count: committedQuery ? data?.total : undefined},
                {value: 'bookmarks', label: '收藏片段', count: bookmarks.length},
              ]}
            />
          </div>
        }
      />

      {view === 'results' ? (
        <>
          <form
            className="wb-search-bar"
            onSubmit={e => {
              e.preventDefault()
              submitQuery(inputValue)
            }}
          >
            <Search size={17} className="wb-search-bar-icon" aria-hidden="true" />
            <input
              ref={inputRef}
              type="search"
              className="wb-search-input"
              placeholder="搜课堂原话、公式概念、智学摘要或学习笔记…"
              value={inputValue}
              onChange={e => setInputValue(e.target.value)}
            />
            {inputValue && (
              <button
                type="button"
                className="wb-icon-btn"
                aria-label="清空关键词"
                onClick={() => submitQuery('')}
              >
                <X size={15} />
              </button>
            )}
            <button type="submit" className="wb-btn wb-btn-primary wb-btn-sm">
              搜索
            </button>
          </form>

          <div className="wb-search-filters">
            <div className="wb-search-course-select">
              <SearchSelect
                id="search-course-filter"
                name="searchCourse"
                label="课程范围"
                placeholder="全部课程"
                value={courseId}
                options={courseOptions}
                resetSearchOnClose
                onChange={val => setCourseId(val || 'all')}
              />
            </div>

            <SegmentedTabs<MaterialFilter>
              id="search-material-filter"
              value={materialType}
              onChange={setMaterialType}
              ariaLabel="材料类型筛选"
              options={[
                {value: 'all', label: '全部材料'},
                {value: 'transcript', label: '原话'},
                {value: 'summary', label: '摘要'},
                {value: 'note', label: '笔记'},
              ]}
            />

            <div className="wb-search-dates">
              <input
                type="date"
                className="wb-input wb-search-date-input"
                aria-label="开始日期"
                value={dateFrom}
                onChange={e => setDateFrom(e.target.value)}
              />
              <span className="wb-search-date-sep">–</span>
              <input
                type="date"
                className="wb-input wb-search-date-input"
                aria-label="结束日期"
                value={dateTo}
                onChange={e => setDateTo(e.target.value)}
              />
            </div>

            {hasFilters && (
              <button
                type="button"
                className="wb-btn wb-btn-ghost wb-btn-sm"
                onClick={() => {
                  setCourseId('all')
                  setMaterialType('all')
                  setDateFrom('')
                  setDateTo('')
                }}
              >
                重置筛选
              </button>
            )}
          </div>

          {coverage && (
            <div className="wb-search-coverage">
              <div className="wb-search-coverage-row">
                <span className="wb-search-coverage-stat">
                  已索引 <strong>{coverage.indexed_courses}</strong> / {coverage.total_courses} 门课 ·{' '}
                  <strong>{coverage.indexed_lessons}</strong> 讲（{coverage.indexed_segments} 条原话
                  {coverage.indexed_summaries > 0 ? ` · ${coverage.indexed_summaries} 份摘要` : ''}
                  {coverage.indexed_notes > 0 ? ` · ${coverage.indexed_notes} 份笔记` : ''}）
                </span>
                {unfetchedCourses.length > 0 && (
                  <button
                    type="button"
                    className="wb-search-coverage-toggle"
                    aria-expanded={coverageOpen}
                    onClick={() => setCoverageOpen(v => !v)}
                  >
                    {coverageOpen ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                    <span>{unfetchedCourses.length} 门课程尚未获取本地材料</span>
                  </button>
                )}
              </div>

              {coverageOpen && unfetchedCourses.length > 0 && (
                <div className="wb-search-unfetched-list">
                  {unfetchedCourses.map(c => (
                    <button
                      key={c.course_id}
                      type="button"
                      className="wb-search-unfetched-chip"
                      onClick={() => onNavigate(packHref(c.course_id))}
                    >
                      <span>{c.course_name}</span>
                      <ArrowUpRight size={12} aria-hidden="true" />
                    </button>
                  ))}
                </div>
              )}
            </div>
          )}

          {error && <div className="wb-alert wb-alert-red">{error}</div>}

          {!committedQuery.trim() ? (
            <div className="wb-search-idle">
              {(data?.frequent.length ?? 0) > 0 && (
                <div className="wb-search-chip-group">
                  <div className="wb-search-chip-title">
                    <Sparkles size={13} aria-hidden="true" />
                    <span>常用搜索</span>
                  </div>
                  <div className="wb-search-chips">
                    {data!.frequent.map(item => (
                      <button
                        key={item.query}
                        type="button"
                        className="wb-search-chip"
                        onClick={() => submitQuery(item.query)}
                      >
                        <span>{item.query}</span>
                        <small>{item.count}</small>
                      </button>
                    ))}
                  </div>
                </div>
              )}

              {(data?.history.length ?? 0) > 0 && (
                <div className="wb-search-chip-group">
                  <div className="wb-search-chip-head">
                    <div className="wb-search-chip-title">
                      <History size={13} aria-hidden="true" />
                      <span>最近搜索</span>
                    </div>
                    <button
                      type="button"
                      className="wb-btn wb-btn-ghost wb-btn-xs"
                      onClick={() => void handleDeleteHistory()}
                    >
                      清空
                    </button>
                  </div>
                  <div className="wb-search-chips">
                    {data!.history.map(term => (
                      <span key={term} className="wb-search-chip is-removable">
                        <button
                          type="button"
                          className="wb-search-chip-main"
                          onClick={() => submitQuery(term)}
                        >
                          {term}
                        </button>
                        <button
                          type="button"
                          className="wb-search-chip-del"
                          aria-label={`删除 ${term}`}
                          onClick={() => void handleDeleteHistory(term)}
                        >
                          <X size={11} />
                        </button>
                      </span>
                    ))}
                  </div>
                </div>
              )}

              {(data?.history.length ?? 0) === 0 && (data?.frequent.length ?? 0) === 0 && (
                <EmptyState
                  compact
                  icon={<Search size={24} />}
                  title="输入关键词搜索整个学期"
                  description={
                    coverage && coverage.indexed_lessons === 0
                      ? '当前尚未获取任何课次材料，可先前往 AI 资料包批量获取。'
                      : '支持跨课程检索字幕原话、智学摘要与本地笔记，直接跳转回放时间点。'
                  }
                  action={
                    coverage && coverage.indexed_lessons === 0 ? (
                      <button
                        type="button"
                        className="wb-btn wb-btn-primary wb-btn-sm"
                        onClick={() => onNavigate('#/pack')}
                      >
                        前往获取课程材料
                      </button>
                    ) : undefined
                  }
                />
              )}
            </div>
          ) : loading ? (
            <div className="wb-skeleton-stack">
              <SkeletonBlock className="h-28 w-full" />
              <SkeletonBlock className="h-28 w-full" />
              <SkeletonBlock className="h-28 w-full" />
            </div>
          ) : (data?.hits.length ?? 0) === 0 ? (
            <EmptyState
              compact
              icon={<Search size={24} />}
              title={`未找到与「${committedQuery}」匹配的本地内容`}
              description={
                unfetchedCourses.length > 0
                  ? `已检索 ${coverage?.indexed_lessons ?? 0} 讲；另有 ${unfetchedCourses.length} 门课程尚未获取本地材料，可能包含相关内容。`
                  : hasFilters
                    ? '当前筛选条件下无匹配，可尝试放宽课程、日期或材料类型范围。'
                    : '所有已获取课次中均未提及该词，可以换个同义词或更短的关键词试试。'
              }
              action={
                unfetchedCourses.length > 0 ? (
                  <button
                    type="button"
                    className="wb-btn wb-btn-secondary wb-btn-sm"
                    onClick={() => onNavigate('#/pack')}
                  >
                    去获取未同步课程材料
                  </button>
                ) : undefined
              }
            />
          ) : (
            <div className="wb-search-results">
              <div className="wb-search-result-meta">
                找到 <strong>{data!.total}</strong> 条结果
              </div>
              {data!.hits.map(hit => {
                const href = courseHref(hit.course_id, hit.lesson_id, hit.start)
                return (
                  <article key={hit.id} className="wb-search-hit">
                    <div className="wb-search-hit-body">
                      <div className="wb-search-hit-head">
                        <span className="wb-search-hit-course">{hit.course_name}</span>
                        <span className="wb-search-hit-sep">·</span>
                        <span className="wb-search-hit-lesson">{hit.lesson_title}</span>
                        {hit.lesson_date && (
                          <span className="wb-search-hit-date">{hit.lesson_date}</span>
                        )}
                        <StatusBadge tone="neutral">
                          {MATERIAL_LABELS[hit.material_type] || hit.material_type}
                        </StatusBadge>
                        {hit.start !== null && (
                          <span className="wb-search-hit-time">
                            <Clock size={11} aria-hidden="true" />
                            {formatClock(hit.start)}
                          </span>
                        )}
                      </div>

                      <div className="wb-search-hit-excerpt">
                        {hit.context_before && (
                          <span className="wb-search-hit-ctx">{hit.context_before} </span>
                        )}
                        <span className="wb-search-hit-match">
                          {renderHighlighted(hit.text, hit.matched_terms)}
                        </span>
                        {hit.context_after && (
                          <span className="wb-search-hit-ctx"> {hit.context_after}</span>
                        )}
                      </div>

                      <div className="wb-search-hit-actions">
                        {hit.has_recording && (
                          <button
                            type="button"
                            className="wb-search-action"
                            onClick={() => onNavigate(href)}
                          >
                            <Play size={12} aria-hidden="true" />
                            <span>播放回放</span>
                          </button>
                        )}
                        <button
                          type="button"
                          className="wb-search-action"
                          onClick={() => onNavigate(href)}
                        >
                          <FileText size={12} aria-hidden="true" />
                          <span>定位原文</span>
                        </button>
                        {hit.nearby_slide && (
                          <button
                            type="button"
                            className="wb-search-action"
                            onClick={() =>
                              setPreviewSlide({
                                url: hit.nearby_slide!.url,
                                title: `${hit.course_name} · ${hit.lesson_title}`,
                                time: hit.nearby_slide!.start,
                              })
                            }
                          >
                            <ImageIcon size={12} aria-hidden="true" />
                            <span>附近 PPT</span>
                          </button>
                        )}
                        <button
                          type="button"
                          className={`wb-search-action ${hit.bookmarked ? 'is-active' : ''}`}
                          onClick={() => void handleToggleBookmark(hit)}
                        >
                          <Bookmark size={12} aria-hidden="true" />
                          <span>{hit.bookmarked ? '已收藏' : '收藏'}</span>
                        </button>
                      </div>
                    </div>

                    {hit.nearby_slide && (
                      <button
                        type="button"
                        className="wb-search-hit-thumb"
                        aria-label="放大查看附近课件"
                        onClick={() =>
                          setPreviewSlide({
                            url: hit.nearby_slide!.url,
                            title: `${hit.course_name} · ${hit.lesson_title}`,
                            time: hit.nearby_slide!.start,
                          })
                        }
                      >
                        <img src={hit.nearby_slide.url} alt="" loading="lazy" />
                        <span>{formatClock(hit.nearby_slide.start)}</span>
                      </button>
                    )}
                  </article>
                )
              })}
            </div>
          )}
        </>
      ) : bookmarks.length === 0 ? (
        <EmptyState
          compact
          icon={<Bookmark size={24} />}
          title="暂无收藏片段"
          description="在搜索结果中点击「收藏」，可以把重要原话和对应回放时间点收在这里。"
        />
      ) : (
        <div className="wb-search-results">
          {bookmarks.map(item => {
            const href = courseHref(item.course_id, item.lesson_id, item.start)
            return (
              <article key={item.id} className="wb-search-hit">
                <div className="wb-search-hit-body">
                  <div className="wb-search-hit-head">
                    <span className="wb-search-hit-course">{item.course_name}</span>
                    <span className="wb-search-hit-sep">·</span>
                    <span className="wb-search-hit-lesson">{item.lesson_title}</span>
                    {item.lesson_date && (
                      <span className="wb-search-hit-date">{item.lesson_date}</span>
                    )}
                    <StatusBadge tone="neutral">
                      {MATERIAL_LABELS[item.material_type] || item.material_type}
                    </StatusBadge>
                    {item.start !== null && (
                      <span className="wb-search-hit-time">
                        <Clock size={11} aria-hidden="true" />
                        {formatClock(item.start)}
                      </span>
                    )}
                  </div>
                  <div className="wb-search-hit-excerpt">
                    <span className="wb-search-hit-match">{item.text}</span>
                  </div>
                  <div className="wb-search-hit-actions">
                    <button
                      type="button"
                      className="wb-search-action"
                      onClick={() => onNavigate(href)}
                    >
                      <Play size={12} aria-hidden="true" />
                      <span>跳转课次</span>
                    </button>
                    {item.nearby_slide && (
                      <button
                        type="button"
                        className="wb-search-action"
                        onClick={() =>
                          setPreviewSlide({
                            url: item.nearby_slide!.url,
                            title: `${item.course_name} · ${item.lesson_title}`,
                            time: item.nearby_slide!.start,
                          })
                        }
                      >
                        <ImageIcon size={12} aria-hidden="true" />
                        <span>查看 PPT</span>
                      </button>
                    )}
                    <button
                      type="button"
                      className="wb-search-action is-danger"
                      onClick={() => void handleRemoveBookmark(item.id)}
                    >
                      <Trash2 size={12} aria-hidden="true" />
                      <span>移除</span>
                    </button>
                  </div>
                </div>
              </article>
            )
          })}
        </div>
      )}

      {previewSlide && (
        <div
          className="wb-slide-lightbox"
          role="dialog"
          aria-modal="true"
          onClick={() => setPreviewSlide(null)}
        >
          <div className="wb-slide-lightbox-inner" onClick={e => e.stopPropagation()}>
            <div className="wb-slide-lightbox-head">
              <span>
                {previewSlide.title}
                {previewSlide.time !== undefined ? ` · ${formatClock(previewSlide.time)}` : ''}
              </span>
              <button
                type="button"
                className="wb-icon-btn"
                aria-label="关闭大图"
                onClick={() => setPreviewSlide(null)}
              >
                <X size={16} />
              </button>
            </div>
            <img src={previewSlide.url} alt="" />
          </div>
        </div>
      )}
    </div>
  )
}
