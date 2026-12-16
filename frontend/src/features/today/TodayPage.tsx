import {useCallback, useEffect, useMemo, useState} from 'react'
import {
  ArrowUpRight,
  BellPlus,
  CalendarDays,
  CheckCheck,
  ListPlus,
  LogIn,
  Play,
  Sparkles,
  X,
} from 'lucide-react'
import {api} from '@/app/api'
import {courseHref} from '@/app/router'
import {useApp} from '@/app/store'
import type {ClueItem, ClueKind, ClueStatus, TodayResponse} from '@/app/types'
import {formatClock} from '@/shared/lib/format'
import {Checkbox} from '@/shared/ui/checkbox'
import {EmptyState, PageHeader, SkeletonBlock, StatusBadge} from '@/shared/ui/workbench'

const CLASS_STATUS_LABEL = {
  ongoing: '上课中',
  upcoming: '待上课',
  finished: '已结束',
} as const

const WEEKDAY_LABELS = ['', '周一', '周二', '周三', '周四', '周五', '周六', '周日'] as const

const ALLOWED_CLUE_KINDS = new Set<string>(['homework', 'exam', 'schedule'])

const KIND_TONES: Record<ClueKind, 'blue' | 'amber' | 'danger'> = {
  homework: 'blue',
  exam: 'danger',
  schedule: 'amber',
}

function formatWeekday(val: string | number | undefined): string {
  if (typeof val === 'number') return WEEKDAY_LABELS[val] || ''
  const num = Number(val)
  if (Number.isInteger(num) && num >= 1 && num <= 7) return WEEKDAY_LABELS[num]
  return val || ''
}

export function TodayPage({onNavigate}: {onNavigate: (href: string) => void}) {
  const {state, toggleTask, login, notify, refresh} = useApp()
  const [data, setData] = useState<TodayResponse | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')
  const [busyClueId, setBusyClueId] = useState<string | null>(null)

  const load = useCallback(async (silent = false) => {
    if (!silent) setLoading(true)
    setError('')
    try {
      const todayRes = await api<TodayResponse>('/today')
      setData(todayRes)
    } catch (err) {
      setError(err instanceof Error ? err.message : '无法加载今日概览')
    } finally {
      if (!silent) setLoading(false)
    }
  }, [])

  useEffect(() => {
    void load()
  }, [load, state?.auth.logged_in])

  const handleClueTask = useCallback(
    async (clue: ClueItem) => {
      setBusyClueId(clue.id)
      try {
        await api(`/clues/${encodeURIComponent(clue.id)}/to-task`, {
          method: 'POST',
          body: JSON.stringify({title: clue.title || undefined}),
        })
        notify('已加入待完成作业', 'success')
        await Promise.all([load(true), refresh()])
      } catch (err) {
        notify(err instanceof Error ? err.message : '加入待办失败', 'danger')
      } finally {
        setBusyClueId(null)
      }
    },
    [load, refresh, notify],
  )

  const handleClueStatus = useCallback(
    async (clue: ClueItem, status: ClueStatus, message: string) => {
      setBusyClueId(clue.id)
      try {
        await api(`/clues/${encodeURIComponent(clue.id)}`, {
          method: 'PATCH',
          body: JSON.stringify({status}),
        })
        notify(message, 'default')
        await Promise.all([load(true), refresh()])
      } catch (err) {
        notify(err instanceof Error ? err.message : '更新线索状态失败', 'danger')
      } finally {
        setBusyClueId(null)
      }
    },
    [load, refresh, notify],
  )

  const pendingClues = useMemo(
    () =>
      (data?.pending_clues ?? []).filter(
        c => ALLOWED_CLUE_KINDS.has(c.kind) && (!c.status || c.status === 'pending'),
      ),
    [data?.pending_clues],
  )

  if (loading && !data) {
    return (
      <div className="wb-page">
        <SkeletonBlock className="h-9 w-44 mb-5" />
        <div className="wb-skeleton-stack">
          <SkeletonBlock className="h-28 w-full" />
          <SkeletonBlock className="h-40 w-full" />
        </div>
      </div>
    )
  }

  const upcomingTasks = data?.upcoming_tasks ?? []
  const hasTasks = upcomingTasks.length > 0
  const hasContent =
    Boolean(data?.today_classes.length) ||
    Boolean(data?.next_class) ||
    hasTasks ||
    pendingClues.length > 0

  return (
    <div className="wb-page wb-today-page">
      <PageHeader
        title="今日"
        meta={
          data ? (
            <span className="wb-today-date">
              {data.date} · {formatWeekday(data.weekday)}
            </span>
          ) : undefined
        }
      />

      {data?.auth_warning && (
        <div
          className={`wb-alert ${data.auth_warning.includes('过期') ? 'wb-alert-amber' : 'wb-alert-blue'}`}
        >
          <span>
            {data.auth_warning.includes('过期')
              ? '北航登录已过期，新课次将暂停同步；本地已获取内容仍可正常查看。'
              : '当前离线，仅展示本地已有课堂材料与进度。'}
          </span>
          <button type="button" className="wb-btn wb-btn-secondary wb-btn-sm" onClick={() => void login()}>
            <LogIn size={13} aria-hidden="true" />
            <span>{data.auth_warning.includes('过期') ? '重新登录' : '登录 SSO'}</span>
          </button>
        </div>
      )}

      {error && <div className="wb-alert wb-alert-red">{error}</div>}

      {!hasContent ? (
        <EmptyState
          compact
          icon={<CalendarDays size={24} />}
          title="今天还没有课堂动态"
          action={
            <button
              type="button"
              className="wb-btn wb-btn-primary wb-btn-sm"
              onClick={() => onNavigate('#/timetable')}
            >
              查看课程表
            </button>
          }
        />
      ) : (
        <div className="wb-today-grid">
          {/* Today's schedule or next class */}
          <section className={`wb-today-card ${!hasTasks ? 'wb-today-span-2' : ''}`}>
            <div className="wb-today-card-head">
              <div className="wb-today-card-title">
                <CalendarDays size={15} aria-hidden="true" />
                <span>{data?.is_free_day ? '今日无课' : `今日课程（${data?.today_classes.length ?? 0}）`}</span>
              </div>
              <button
                type="button"
                className="wb-today-link"
                onClick={() => onNavigate('#/timetable')}
              >
                <span>课程表</span>
                <ArrowUpRight size={13} aria-hidden="true" />
              </button>
            </div>

            {data?.today_classes.length ? (
              <div className="wb-today-list">
                {data.today_classes.map((cls, idx) => (
                  <button
                    key={`${cls.course_id}-${cls.time}-${idx}`}
                    type="button"
                    className={`wb-today-row is-clickable ${cls.status === 'ongoing' ? 'is-ongoing' : ''}`}
                    onClick={() => onNavigate(courseHref(cls.course_id))}
                  >
                    <span className="wb-today-time">{cls.time}</span>
                    <span className="wb-today-main">
                      <strong>{cls.name}</strong>
                      {cls.room && <small>{cls.room}</small>}
                    </span>
                    <StatusBadge
                      tone={
                        cls.status === 'ongoing'
                          ? 'blue'
                          : cls.status === 'upcoming'
                            ? 'green'
                            : 'neutral'
                      }
                    >
                      {CLASS_STATUS_LABEL[cls.status]}
                    </StatusBadge>
                  </button>
                ))}
              </div>
            ) : data?.next_class ? (
              <button
                type="button"
                className="wb-today-row is-clickable"
                onClick={() => onNavigate(courseHref(data.next_class!.course_id))}
              >
                <span className="wb-today-time">
                  {data.next_class.is_today
                    ? data.next_class.time
                    : `${data.next_class.date.slice(5)} ${data.next_class.time}`}
                </span>
                <span className="wb-today-main">
                  <strong>下一节：{data.next_class.name}</strong>
                  {data.next_class.room && <small>{data.next_class.room}</small>}
                </span>
                <ArrowUpRight size={14} aria-hidden="true" />
              </button>
            ) : (
              <div className="wb-today-muted">本学期课表暂无待上课程</div>
            )}
          </section>

          {/* Confirmed upcoming & overdue tasks */}
          {hasTasks && (
            <section className="wb-today-card">
              <div className="wb-today-card-head">
                <div className="wb-today-card-title">
                  <CheckCheck size={15} aria-hidden="true" />
                  <span>待办与临期任务</span>
                </div>
                <button
                  type="button"
                  className="wb-today-link"
                  onClick={() => onNavigate('#/tasks')}
                >
                  <span>全部</span>
                  <ArrowUpRight size={13} aria-hidden="true" />
                </button>
              </div>
              <div className="wb-today-list">
                {upcomingTasks.slice(0, 6).map(task => {
                  const due = task.deadline || (task as {due_date?: string}).due_date
                  return (
                    <div key={task.id} className="wb-today-row">
                      <Checkbox
                        checked={task.done}
                        onCheckedChange={checked =>
                          void toggleTask(task.id, Boolean(checked)).then(() => load(true))
                        }
                        aria-label={task.text}
                      />
                      <span className="wb-today-main">
                        <strong>{task.text}</strong>
                        <small>
                          {task.course_name}
                          {due ? ` · 截止 ${due}` : ''}
                        </small>
                      </span>
                    </div>
                  )
                })}
              </div>
            </section>
          )}

          {/* Pending clues action desk */}
          {pendingClues.length > 0 && (
            <section className="wb-today-card wb-today-span-2">
              <div className="wb-today-card-head">
                <div className="wb-today-card-title">
                  <Sparkles size={15} aria-hidden="true" />
                  <span>待核对线索</span>
                </div>
                <button
                  type="button"
                  className="wb-today-link"
                  onClick={() => onNavigate('#/tasks')}
                >
                  <span>全部</span>
                  <ArrowUpRight size={13} aria-hidden="true" />
                </button>
              </div>
              <div className="wb-today-clues-list">
                {pendingClues.slice(0, 6).map(clue => {
                  const isBusy = busyClueId === clue.id
                  const href = courseHref(clue.course_id, clue.lesson_id, clue.start)
                  return (
                    <article key={clue.id} className="wb-today-clue-card">
                      <div className="wb-clue-head">
                        <StatusBadge tone={KIND_TONES[clue.kind] || 'blue'}>
                          {clue.kind_label}
                        </StatusBadge>
                        <span className="wb-search-hit-course">{clue.course_name}</span>
                        {clue.lesson_title && (
                          <>
                            <span className="wb-search-hit-sep">·</span>
                            <span className="wb-search-hit-lesson">{clue.lesson_title}</span>
                          </>
                        )}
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

                      {clue.title ? (
                        <>
                          <p className="wb-clue-title">{clue.title}</p>
                          <p className="wb-clue-quote is-secondary">{clue.quote}</p>
                        </>
                      ) : (
                        <p className="wb-clue-quote">{clue.quote}</p>
                      )}

                      <div className="wb-clue-decision">
                        <button
                          type="button"
                          className="wb-clue-btn is-primary"
                          disabled={isBusy}
                          onClick={() => void handleClueTask(clue)}
                        >
                          <ListPlus size={13} aria-hidden="true" />
                          <span>加入待办</span>
                        </button>
                        <button
                          type="button"
                          className="wb-clue-btn"
                          disabled={isBusy}
                          onClick={() =>
                            void handleClueStatus(clue, 'confirmed', '已加入重要事项')
                          }
                        >
                          <BellPlus size={13} aria-hidden="true" />
                          <span>加入重要事项</span>
                        </button>
                        <button
                          type="button"
                          className="wb-clue-btn is-quiet"
                          disabled={isBusy}
                          onClick={() => void handleClueStatus(clue, 'ignored', '已忽略')}
                        >
                          <X size={13} aria-hidden="true" />
                          <span>忽略</span>
                        </button>
                      </div>
                    </article>
                  )
                })}
              </div>
            </section>
          )}
        </div>
      )}
    </div>
  )
}
