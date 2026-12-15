import {useCallback, useEffect, useMemo, useState} from 'react'
import {
  ArrowUpRight,
  Bell,
  BellPlus,
  Bookmark,
  CheckSquare,
  ChevronDown,
  ChevronUp,
  ListPlus,
  NotebookPen,
  Play,
  RotateCcw,
  Sparkles,
  X,
} from 'lucide-react'
import {api} from '@/app/api'
import {courseHref} from '@/app/router'
import {useApp} from '@/app/store'
import type {ClueItem, ClueKind, CluesResponse, ClueStatus} from '@/app/types'
import {formatClock} from '@/shared/lib/format'
import {Checkbox} from '@/shared/ui/checkbox'
import {SearchSelect, type SelectOption} from '@/shared/ui/search-select'
import {
  EmptyState,
  PageHeader,
  SegmentedTabs,
  SkeletonBlock,
  StatusBadge,
} from '@/shared/ui/workbench'

type TaskTab = 'clues' | 'todo' | 'done' | 'notices'
type ClueStatusFilter = 'pending' | 'bookmarked' | 'ignored'
type ClueKindFilter = 'all' | ClueKind

const CLUE_KINDS: {value: ClueKindFilter; label: string}[] = [
  {value: 'all', label: '全部'},
  {value: 'homework', label: '作业'},
  {value: 'exam', label: '考试'},
  {value: 'schedule', label: '课程变动'},
  {value: 'grading', label: '考核要求'},
  {value: 'emphasis', label: '重点强调'},
]

const KIND_TONES: Record<ClueKind, 'blue' | 'amber' | 'green' | 'danger' | 'neutral'> = {
  homework: 'blue',
  exam: 'danger',
  schedule: 'amber',
  grading: 'neutral',
  emphasis: 'green',
}

export function TasksPage({onNavigate}: {onNavigate: (href: string) => void}) {
  const {state, loading, toggleTask, refresh, notify} = useApp()
  const [tab, setTab] = useState<TaskTab>('clues')
  const [courseFilter, setCourseFilter] = useState('all')
  const [clueKind, setClueKind] = useState<ClueKindFilter>('all')
  const [clueStatus, setClueStatus] = useState<ClueStatusFilter>('pending')
  const [cluesData, setCluesData] = useState<CluesResponse | null>(null)
  const [cluesLoading, setCluesLoading] = useState(false)
  const [cluesError, setCluesError] = useState('')
  const [busyId, setBusyId] = useState<string | null>(null)
  const [expandedCtx, setExpandedCtx] = useState<Record<string, boolean>>({})

  const tasks = state?.tasks ?? []
  const notices = state?.notices ?? []

  const loadClues = useCallback(async () => {
    setCluesLoading(true)
    setCluesError('')
    try {
      const params = new URLSearchParams({include_ignored: 'true'})
      if (courseFilter !== 'all') params.set('course_id', courseFilter)
      const res = await api<CluesResponse>(`/clues?${params.toString()}`)
      setCluesData(res)
    } catch (err) {
      setCluesError(err instanceof Error ? err.message : '无法加载课堂线索')
    } finally {
      setCluesLoading(false)
    }
  }, [courseFilter])

  useEffect(() => {
    void loadClues()
  }, [loadClues])

  const allClues = cluesData?.clues ?? []

  const confirmedNoticeClues = useMemo(
    () => allClues.filter(c => c.status === 'confirmed' && !c.task_id),
    [allClues],
  )

  const statusFilteredClues = useMemo(() => {
    if (clueStatus === 'pending') return allClues.filter(c => c.status === 'pending')
    if (clueStatus === 'ignored') return allClues.filter(c => c.status === 'ignored')
    return allClues.filter(c => c.bookmarked)
  }, [allClues, clueStatus])

  const visibleClues = useMemo(() => {
    if (clueKind === 'all') return statusFilteredClues
    return statusFilteredClues.filter(c => c.kind === clueKind)
  }, [statusFilteredClues, clueKind])

  const kindCountsInView = useMemo(() => {
    const counts: Partial<Record<ClueKind, number>> = {}
    for (const c of statusFilteredClues) {
      counts[c.kind] = (counts[c.kind] ?? 0) + 1
    }
    return counts
  }, [statusFilteredClues])

  const visibleKindPills = useMemo(
    () =>
      CLUE_KINDS.filter(
        item =>
          item.value === 'all' ||
          item.value === clueKind ||
          (kindCountsInView[item.value] ?? 0) > 0,
      ),
    [kindCountsInView, clueKind],
  )

  const courseOptions = useMemo<SelectOption[]>(() => {
    const map = new Map<string, string>()
    for (const c of state?.courses ?? []) map.set(c.id, c.name)
    for (const t of tasks) map.set(t.course_id, t.course_name)
    for (const n of notices) map.set(n.course_id, n.course_name)
    for (const cl of allClues) map.set(cl.course_id, cl.course_name)
    return [
      {value: 'all', label: '全部课程'},
      ...[...map.entries()].map(([id, name]) => ({value: id, label: name})),
    ]
  }, [state?.courses, tasks, notices, allClues])

  const filteredTasks = useMemo(
    () =>
      tasks.filter(t => {
        if (courseFilter !== 'all' && t.course_id !== courseFilter) return false
        return tab === 'todo' ? !t.done : t.done
      }),
    [tasks, courseFilter, tab],
  )

  const filteredNotices = useMemo(
    () =>
      notices.filter(n => (courseFilter === 'all' ? true : n.course_id === courseFilter)),
    [notices, courseFilter],
  )

  const handlePatchClue = useCallback(
    async (clue: ClueItem, patch: {status?: ClueStatus; bookmarked?: boolean}, message?: string) => {
      setBusyId(clue.id)
      try {
        await api(`/clues/${encodeURIComponent(clue.id)}`, {
          method: 'PATCH',
          body: JSON.stringify(patch),
        })
        if (message) notify(message, 'default')
        await loadClues()
      } catch (err) {
        notify(err instanceof Error ? err.message : '更新线索状态失败', 'danger')
      } finally {
        setBusyId(null)
      }
    },
    [loadClues, notify],
  )

  const handleConvertToTask = useCallback(
    async (clue: ClueItem) => {
      setBusyId(clue.id)
      try {
        await api(`/clues/${encodeURIComponent(clue.id)}/to-task`, {
          method: 'POST',
          body: JSON.stringify({}),
        })
        notify('已加入待完成作业', 'success')
        await Promise.all([loadClues(), refresh()])
      } catch (err) {
        notify(err instanceof Error ? err.message : '转为待办失败', 'danger')
      } finally {
        setBusyId(null)
      }
    },
    [loadClues, refresh, notify],
  )

  const todoCount = tasks.filter(t => !t.done).length
  const doneCount = tasks.filter(t => t.done).length
  const pendingClueCount = cluesData?.counts.pending ?? 0
  const totalNoticesCount = filteredNotices.length + confirmedNoticeClues.length

  if (loading && !state) {
    return (
      <div className="wb-page">
        <SkeletonBlock className="h-8 w-44 mb-6" />
        <div className="wb-skeleton-stack">
          <SkeletonBlock className="h-20 w-full" />
          <SkeletonBlock className="h-20 w-full" />
          <SkeletonBlock className="h-20 w-full" />
        </div>
      </div>
    )
  }

  return (
    <div className="wb-page">
      <PageHeader title="作业与事项" />

      <div className="wb-tasks-toolbar">
        <SegmentedTabs<TaskTab>
          id="tasks-tabs"
          value={tab}
          onChange={setTab}
          ariaLabel="作业与事项分类"
          options={[
            {value: 'clues', label: '课堂线索', count: pendingClueCount},
            {value: 'todo', label: '待完成作业', count: todoCount},
            {value: 'notices', label: '重要事项', count: totalNoticesCount},
            {value: 'done', label: '已完成', count: doneCount},
          ]}
        />

        {courseOptions.length > 2 && (
          <div className="wb-tasks-course-filter">
            <SearchSelect
              id="tasks-course-filter"
              name="courseFilter"
              label="按课程筛选"
              placeholder="全部课程"
              value={courseFilter}
              options={courseOptions}
              resetSearchOnClose
              onChange={val => setCourseFilter(val || 'all')}
            />
          </div>
        )}
      </div>

      {tab === 'clues' ? (
        <div className="wb-clues-section">
          <div className="wb-clues-filters">
            <SegmentedTabs<ClueStatusFilter>
              id="clues-status-tabs"
              value={clueStatus}
              onChange={next => {
                setClueStatus(next)
                setClueKind('all')
              }}
              ariaLabel="线索处理状态"
              options={[
                {value: 'pending', label: '待核对', count: cluesData?.counts.pending ?? 0},
                {value: 'bookmarked', label: '收藏', count: cluesData?.counts.bookmarked ?? 0},
                {value: 'ignored', label: '已忽略', count: cluesData?.counts.ignored ?? 0},
              ]}
            />

            {visibleKindPills.length > 2 && (
              <div className="wb-clues-kind-pills" role="group" aria-label="线索类别筛选">
                {visibleKindPills.map(item => {
                  const active = clueKind === item.value
                  const count =
                    item.value === 'all' ? undefined : kindCountsInView[item.value]
                  return (
                    <button
                      key={item.value}
                      type="button"
                      className={`wb-clue-kind-pill ${active ? 'is-active' : ''}`}
                      aria-pressed={active}
                      onClick={() => setClueKind(item.value)}
                    >
                      <span>{item.label}</span>
                      {count !== undefined && count > 0 && <small>{count}</small>}
                    </button>
                  )
                })}
              </div>
            )}
          </div>

          {cluesData?.coverage && cluesData.coverage.unfetched_lessons > 0 && (
            <div className="wb-clues-coverage">
              <span>
                已扫描 {cluesData.coverage.scanned_lessons} / {cluesData.coverage.total_lessons} 讲
              </span>
              <button
                type="button"
                className="wb-search-coverage-toggle"
                onClick={() => onNavigate('#/pack')}
              >
                <span>获取其余 {cluesData.coverage.unfetched_lessons} 讲材料</span>
                <ArrowUpRight size={13} aria-hidden="true" />
              </button>
            </div>
          )}

          {cluesError && <div className="wb-alert wb-alert-red">{cluesError}</div>}

          {cluesLoading && !cluesData ? (
            <div className="wb-skeleton-stack">
              <SkeletonBlock className="h-24 w-full" />
              <SkeletonBlock className="h-24 w-full" />
            </div>
          ) : visibleClues.length === 0 ? (
            <EmptyState
              compact
              icon={<Sparkles size={24} />}
              title={
                clueStatus === 'pending'
                  ? '暂无待核对的课堂线索'
                  : clueStatus === 'bookmarked'
                    ? '暂无收藏的线索'
                    : '暂无已忽略线索'
              }
              action={
                cluesData && cluesData.coverage.scanned_lessons === 0 ? (
                  <button
                    type="button"
                    className="wb-btn wb-btn-primary wb-btn-sm"
                    onClick={() => onNavigate('#/pack')}
                  >
                    去获取课程材料
                  </button>
                ) : undefined
              }
            />
          ) : (
            <div className="wb-clues-list">
              {visibleClues.map(clue => {
                const isBusy = busyId === clue.id
                const showCtx = Boolean(expandedCtx[clue.id])
                const hasCtx = Boolean(clue.context_before || clue.context_after)
                const href = courseHref(clue.course_id, clue.lesson_id, clue.start)
                return (
                  <article key={clue.id} className="wb-clue-card">
                    <div className="wb-clue-top">
                      <div className="wb-clue-head">
                        <StatusBadge tone={KIND_TONES[clue.kind] || 'neutral'}>
                          {clue.kind_label}
                        </StatusBadge>
                        <span className="wb-search-hit-course">{clue.course_name}</span>
                        <span className="wb-search-hit-sep">·</span>
                        <span className="wb-search-hit-lesson">{clue.lesson_title}</span>
                        <button
                          type="button"
                          className="wb-clue-time-link"
                          title={clue.has_recording ? '跳转该时间点回放' : '查看该课次'}
                          onClick={() => onNavigate(href)}
                        >
                          <Play size={10} aria-hidden="true" />
                          <span>{formatClock(clue.start)}</span>
                        </button>
                        {clue.mention_count > 1 && (
                          <span className="wb-clue-meta-tag">提及 {clue.mention_count} 次</span>
                        )}
                        {clue.due_hint && (
                          <span className={`wb-clue-due ${clue.date_ambiguous ? 'is-ambiguous' : ''}`}>
                            {clue.due_hint}
                            {clue.date_ambiguous ? ' · 待核对' : ''}
                          </span>
                        )}
                        {clue.updates_previous && (
                          <StatusBadge tone="amber">时间变更</StatusBadge>
                        )}
                      </div>

                      <div className="wb-clue-utils">
                        {hasCtx && (
                          <button
                            type="button"
                            className="wb-clue-util-btn"
                            aria-expanded={showCtx}
                            aria-label={showCtx ? '收起前后文' : '展开前后文'}
                            title={showCtx ? '收起前后文' : '展开前后文'}
                            onClick={() =>
                              setExpandedCtx(prev => ({...prev, [clue.id]: !prev[clue.id]}))
                            }
                          >
                            {showCtx ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
                          </button>
                        )}
                        <button
                          type="button"
                          className={`wb-clue-util-btn ${clue.bookmarked ? 'is-bookmarked' : ''}`}
                          aria-label={clue.bookmarked ? '取消收藏' : '收藏'}
                          title={clue.bookmarked ? '取消收藏' : '收藏'}
                          disabled={isBusy}
                          onClick={() =>
                            void handlePatchClue(
                              clue,
                              {bookmarked: !clue.bookmarked},
                              clue.bookmarked ? '已取消收藏' : '已收藏',
                            )
                          }
                        >
                          <Bookmark size={14} />
                        </button>
                      </div>
                    </div>

                    <p className="wb-clue-quote">{clue.quote}</p>

                    {hasCtx && showCtx && (
                      <div className="wb-clue-context">
                        {clue.context_before && <p>{clue.context_before}</p>}
                        {clue.context_after && <p>{clue.context_after}</p>}
                      </div>
                    )}

                    <div className="wb-clue-decision">
                      {clue.status === 'pending' && (
                        <>
                          {clue.task_id ? (
                            <span className="wb-clue-converted">
                              <CheckSquare size={12} aria-hidden="true" />
                              <span>已加入待办</span>
                            </span>
                          ) : (
                            <button
                              type="button"
                              className="wb-clue-btn is-primary"
                              disabled={isBusy}
                              onClick={() => void handleConvertToTask(clue)}
                            >
                              <ListPlus size={13} aria-hidden="true" />
                              <span>加入待办</span>
                            </button>
                          )}
                          <button
                            type="button"
                            className="wb-clue-btn"
                            disabled={isBusy}
                            onClick={() =>
                              void handlePatchClue(clue, {status: 'confirmed'}, '已加入重要事项')
                            }
                          >
                            <BellPlus size={13} aria-hidden="true" />
                            <span>加入重要事项</span>
                          </button>
                          <button
                            type="button"
                            className="wb-clue-btn is-quiet"
                            disabled={isBusy}
                            onClick={() =>
                              void handlePatchClue(clue, {status: 'ignored'}, '已忽略')
                            }
                          >
                            <X size={13} aria-hidden="true" />
                            <span>忽略</span>
                          </button>
                        </>
                      )}

                      {clue.status === 'confirmed' && (
                        <>
                          {clue.task_id ? (
                            <span className="wb-clue-converted">
                              <CheckSquare size={12} aria-hidden="true" />
                              <span>已加入待办</span>
                            </span>
                          ) : (
                            <span className="wb-clue-converted">
                              <Bell size={12} aria-hidden="true" />
                              <span>已在重要事项</span>
                            </span>
                          )}
                          <button
                            type="button"
                            className="wb-clue-btn is-quiet"
                            disabled={isBusy}
                            onClick={() =>
                              void handlePatchClue(clue, {status: 'pending'}, '已移回待核对')
                            }
                          >
                            <RotateCcw size={12} aria-hidden="true" />
                            <span>移回待核对</span>
                          </button>
                        </>
                      )}

                      {clue.status === 'ignored' && (
                        <button
                          type="button"
                          className="wb-clue-btn"
                          disabled={isBusy}
                          onClick={() =>
                            void handlePatchClue(clue, {status: 'pending'}, '已恢复')
                          }
                        >
                          <RotateCcw size={12} aria-hidden="true" />
                          <span>恢复</span>
                        </button>
                      )}
                    </div>
                  </article>
                )
              })}
            </div>
          )}
        </div>
      ) : tab === 'notices' ? (
        totalNoticesCount === 0 ? (
          <EmptyState compact icon={<Bell size={24} />} title="暂无重要事项" />
        ) : (
          <div className="wb-clues-list">
            {confirmedNoticeClues.map(clue => {
              const isBusy = busyId === clue.id
              const href = courseHref(clue.course_id, clue.lesson_id, clue.start)
              return (
                <article key={`clue-notice-${clue.id}`} className="wb-clue-card">
                  <div className="wb-clue-top">
                    <div className="wb-clue-head">
                      <StatusBadge tone={KIND_TONES[clue.kind] || 'neutral'}>
                        {clue.kind_label}
                      </StatusBadge>
                      <span className="wb-search-hit-course">{clue.course_name}</span>
                      <span className="wb-search-hit-sep">·</span>
                      <span className="wb-search-hit-lesson">{clue.lesson_title}</span>
                      <button
                        type="button"
                        className="wb-clue-time-link"
                        title={clue.has_recording ? '跳转该时间点回放' : '查看该课次'}
                        onClick={() => onNavigate(href)}
                      >
                        <Play size={10} aria-hidden="true" />
                        <span>{formatClock(clue.start)}</span>
                      </button>
                      {clue.due_hint && (
                        <span className={`wb-clue-due ${clue.date_ambiguous ? 'is-ambiguous' : ''}`}>
                          {clue.due_hint}
                          {clue.date_ambiguous ? ' · 待核对' : ''}
                        </span>
                      )}
                    </div>
                  </div>
                  <p className="wb-clue-quote">{clue.quote}</p>
                  <div className="wb-clue-decision">
                    <button
                      type="button"
                      className="wb-clue-btn"
                      disabled={isBusy}
                      onClick={() => void handleConvertToTask(clue)}
                    >
                      <ListPlus size={13} aria-hidden="true" />
                      <span>转为待办</span>
                    </button>
                    <button
                      type="button"
                      className="wb-clue-btn is-quiet"
                      disabled={isBusy}
                      onClick={() =>
                        void handlePatchClue(clue, {status: 'pending'}, '已移出重要事项')
                      }
                    >
                      <RotateCcw size={12} aria-hidden="true" />
                      <span>移回待核对</span>
                    </button>
                  </div>
                </article>
              )
            })}

            {filteredNotices.length > 0 && (
              <div className="wb-surface-list">
                {filteredNotices.map((item, idx) => (
                  <div key={`${item.lesson_id}-${idx}`} className="wb-task-row">
                    <div className="wb-notice-dot" aria-hidden="true" />
                    <div className="wb-task-content">
                      <p className="wb-task-text">{item.text}</p>
                      <div className="wb-task-meta">
                        <span>{item.course_name}</span>
                        <span>·</span>
                        <span>{item.lesson_title}</span>
                      </div>
                    </div>
                    <button
                      type="button"
                      className="wb-amber-pill"
                      onClick={() => onNavigate(courseHref(item.course_id, item.lesson_id))}
                    >
                      <span>回课次核对</span>
                      <ArrowUpRight size={12} aria-hidden="true" />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        )
      ) : filteredTasks.length === 0 ? (
        <EmptyState
          compact
          icon={tab === 'todo' ? <CheckSquare size={24} /> : <NotebookPen size={24} />}
          title={tab === 'todo' ? '当前没有待完成作业' : '还没有已勾选的作业'}
        />
      ) : (
        <div className="wb-surface-list">
          {filteredTasks.map(task => {
            const due = task.deadline || (task as {due_date?: string}).due_date
            return (
              <div key={task.id} className={`wb-task-row ${task.done ? 'is-done' : ''}`}>
                <div className="wb-task-check-wrap">
                  <Checkbox
                    id={`task-${task.id}`}
                    checked={task.done}
                    onCheckedChange={checked => void toggleTask(task.id, Boolean(checked))}
                    aria-label={`标记完成：${task.text}`}
                  />
                </div>
                <label htmlFor={`task-${task.id}`} className="wb-task-content">
                  <p className="wb-task-text">{task.text}</p>
                  <div className="wb-task-meta">
                    <span>{task.course_name}</span>
                    <span>·</span>
                    <span>{task.lesson_title}</span>
                    {due && <span className="wb-deadline-tag">截止：{due}</span>}
                  </div>
                </label>
                <button
                  type="button"
                  className="wb-amber-pill"
                  onClick={() =>
                    onNavigate(
                      courseHref(
                        task.course_id,
                        task.lesson_id,
                        (task as {start?: number}).start,
                      ),
                    )
                  }
                >
                  <span>回课次核对</span>
                  <ArrowUpRight size={12} aria-hidden="true" />
                </button>
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}
