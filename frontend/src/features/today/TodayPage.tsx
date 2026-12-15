import {useCallback, useEffect, useState} from 'react'
import {
  ArrowUpRight,
  Bell,
  BookOpen,
  CalendarDays,
  CheckCheck,
  Clock,
  LogIn,
  Package,
  Play,
  Sparkles,
} from 'lucide-react'
import {api} from '@/app/api'
import {courseHref, packHref} from '@/app/router'
import {useApp} from '@/app/store'
import type {NotificationItem, NotificationsResponse, TodayResponse} from '@/app/types'
import {formatClock, formatShortDate} from '@/shared/lib/format'
import {Checkbox} from '@/shared/ui/checkbox'
import {EmptyState, PageHeader, SkeletonBlock, StatusBadge} from '@/shared/ui/workbench'

const CLASS_STATUS_LABEL = {
  ongoing: '上课中',
  upcoming: '待上课',
  finished: '已结束',
} as const

const WEEKDAY_LABELS = ['', '周一', '周二', '周三', '周四', '周五', '周六', '周日'] as const

function formatWeekday(val: string | number | undefined): string {
  if (typeof val === 'number') return WEEKDAY_LABELS[val] || ''
  const num = Number(val)
  if (Number.isInteger(num) && num >= 1 && num <= 7) return WEEKDAY_LABELS[num]
  return val || ''
}

function isNotifUnread(item: NotificationItem): boolean {
  if (typeof item.unread === 'boolean') return item.unread
  return item.read !== true
}

export function TodayPage({onNavigate}: {onNavigate: (href: string) => void}) {
  const {state, toggleTask, login, notify} = useApp()
  const [data, setData] = useState<TodayResponse | null>(null)
  const [notifications, setNotifications] = useState<NotificationItem[]>([])
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')

  const load = useCallback(async (silent = false) => {
    if (!silent) setLoading(true)
    setError('')
    try {
      const [todayRes, notifRes] = await Promise.all([
        api<TodayResponse>('/today'),
        api<NotificationsResponse>('/notifications').catch(() => ({
          notifications: [],
          unread_count: 0,
          preferences: null,
        })),
      ])
      setData(todayRes)
      setNotifications(notifRes.notifications || [])
    } catch (err) {
      setError(err instanceof Error ? err.message : '无法加载今日概览')
    } finally {
      if (!silent) setLoading(false)
    }
  }, [])

  useEffect(() => {
    void load()
  }, [load, state?.auth.logged_in])

  const markRead = useCallback(
    async (lessonIds?: string[]) => {
      try {
        await api('/today/read', {
          method: 'POST',
          body: JSON.stringify(lessonIds ? {lesson_ids: lessonIds} : {mark_all: true}),
        })
        if (!lessonIds) {
          await api('/notifications/read', {
            method: 'POST',
            body: JSON.stringify({mark_all: true}),
          }).catch(() => undefined)
          notify('已全部标为已读', 'default')
        }
        await load(true)
      } catch {
        // Non-blocking
      }
    },
    [load, notify],
  )

  const handleOpenNotification = useCallback(
    async (item: NotificationItem) => {
      if (isNotifUnread(item)) {
        await api('/notifications/read', {
          method: 'POST',
          body: JSON.stringify({ids: [item.id]}),
        }).catch(() => undefined)
      }
      onNavigate(item.href || '#/today')
    },
    [onNavigate],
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

  const unreadReplays = (data?.recent_replays ?? []).filter(r => r.unread).length
  const unreadNotifs = notifications.filter(isNotifUnread)
  const hasAnyUnread = unreadReplays > 0 || unreadNotifs.length > 0
  const courseNameById = new Map((state?.courses ?? []).map(c => [c.id, c.name]))
  const hasContinueReading = Boolean(data?.continue_reading.length)

  const hasContent =
    Boolean(data?.today_classes.length) ||
    Boolean(data?.next_class) ||
    Boolean(data?.continue_reading.length) ||
    Boolean(data?.recent_replays.length) ||
    Boolean(data?.pending_clues.length) ||
    Boolean(data?.upcoming_tasks.length) ||
    Boolean(data?.pack_updates.length) ||
    Boolean(notifications.length)

  return (
    <div className="wb-page wb-today-page">
      <PageHeader
        title="今日"
        meta={
          <div className="wb-today-header-meta">
            {data && (
              <span className="wb-today-date">
                {data.date} · {formatWeekday(data.weekday)}
              </span>
            )}
            {hasAnyUnread && (
              <button
                type="button"
                className="wb-btn wb-btn-ghost wb-btn-sm"
                onClick={() => void markRead()}
              >
                <CheckCheck size={14} aria-hidden="true" />
                <span>全部已读</span>
              </button>
            )}
          </div>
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
          <section className={`wb-today-card ${!hasContinueReading ? 'wb-today-span-2' : ''}`}>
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
                  {data.next_class.is_today ? data.next_class.time : `${data.next_class.date.slice(5)} ${data.next_class.time}`}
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

          {/* Continue reading */}
          {Boolean(data?.continue_reading.length) && (
            <section className="wb-today-card">
              <div className="wb-today-card-head">
                <div className="wb-today-card-title">
                  <BookOpen size={15} aria-hidden="true" />
                  <span>继续阅读</span>
                </div>
              </div>
              <div className="wb-today-list">
                {data!.continue_reading.slice(0, 4).map(item => (
                  <button
                    key={`${item.course_id}-${item.lesson_id}`}
                    type="button"
                    className="wb-today-row is-clickable"
                    onClick={() =>
                      onNavigate(courseHref(item.course_id, item.lesson_id, item.position_seconds))
                    }
                  >
                    <span className="wb-today-main">
                      <strong>{item.course_name || courseNameById.get(item.course_id) || '课堂'}</strong>
                      {item.lesson_title && <small>{item.lesson_title}</small>}
                    </span>
                    <span className="wb-clue-time-link">
                      <Play size={10} aria-hidden="true" />
                      <span>{formatClock(item.position_seconds)}</span>
                    </span>
                  </button>
                ))}
              </div>
            </section>
          )}

          {/* Recent replays & summaries */}
          {Boolean(data?.recent_replays.length) && (
            <section className="wb-today-card wb-today-span-2">
              <div className="wb-today-card-head">
                <div className="wb-today-card-title">
                  <Clock size={15} aria-hidden="true" />
                  <span>最新回放与摘要</span>
                  {unreadReplays > 0 && <StatusBadge tone="blue">{unreadReplays} 未读</StatusBadge>}
                </div>
              </div>
              <div className="wb-today-list">
                {data!.recent_replays.slice(0, 8).map(item => (
                  <button
                    key={item.lesson_id}
                    type="button"
                    className="wb-today-row is-clickable"
                    onClick={() => {
                      if (item.unread) void markRead([item.lesson_id])
                      onNavigate(courseHref(item.course_id, item.lesson_id))
                    }}
                  >
                    <span className={`wb-today-dot ${item.unread ? 'is-unread' : ''}`} aria-hidden="true" />
                    <span className="wb-today-main">
                      <span className="wb-today-inline">
                        <strong>{item.course_name}</strong>
                        <small>{item.title}</small>
                        {item.date && <small>{item.date.slice(0, 10)}</small>}
                      </span>
                      {item.brief && <span className="wb-today-brief">{item.brief}</span>}
                    </span>
                    {item.has_summary && <StatusBadge tone="green">智学摘要</StatusBadge>}
                  </button>
                ))}
              </div>
            </section>
          )}

          {/* Pending clues */}
          {Boolean(data?.pending_clues.length) && (
            <section className="wb-today-card">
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
                  <span>去处理</span>
                  <ArrowUpRight size={13} aria-hidden="true" />
                </button>
              </div>
              <div className="wb-today-list">
                {data!.pending_clues.slice(0, 5).map(clue => (
                  <button
                    key={clue.id}
                    type="button"
                    className="wb-today-row is-clickable"
                    onClick={() => onNavigate(courseHref(clue.course_id, clue.lesson_id, clue.start))}
                  >
                    <span className="wb-today-main">
                      <span className="wb-today-inline">
                        <StatusBadge tone={clue.kind === 'exam' ? 'danger' : 'amber'}>
                          {clue.kind_label}
                        </StatusBadge>
                        <strong>{clue.course_name}</strong>
                        {clue.due_hint && <small>{clue.due_hint} · 待核对</small>}
                      </span>
                      <span className="wb-today-brief">{clue.quote}</span>
                    </span>
                  </button>
                ))}
              </div>
            </section>
          )}

          {/* Confirmed upcoming tasks */}
          {Boolean(data?.upcoming_tasks.length) && (
            <section className="wb-today-card">
              <div className="wb-today-card-head">
                <div className="wb-today-card-title">
                  <CheckCheck size={15} aria-hidden="true" />
                  <span>已确认待办</span>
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
                {data!.upcoming_tasks.slice(0, 6).map(task => {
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

          {/* Course Pack incremental updates */}
          {Boolean(data?.pack_updates.length) && (
            <section className="wb-today-card">
              <div className="wb-today-card-head">
                <div className="wb-today-card-title">
                  <Package size={15} aria-hidden="true" />
                  <span>资料包可增量更新</span>
                </div>
              </div>
              <div className="wb-today-list">
                {data!.pack_updates.map(item => {
                  const newCount = item.summary?.new_lessons ?? item.new_lessons ?? 0
                  const updCount = item.summary?.updated_lessons ?? item.updated_lessons ?? 0
                  return (
                    <button
                      key={item.course_id}
                      type="button"
                      className="wb-today-row is-clickable"
                      onClick={() => onNavigate(item.href || packHref(item.course_id))}
                    >
                      <span className="wb-today-main">
                        <strong>{item.course_name}</strong>
                        <small>
                          {[
                            newCount > 0 ? `新增 ${newCount} 讲` : '',
                            updCount > 0 ? `更新 ${updCount} 讲` : '',
                          ]
                            .filter(Boolean)
                            .join(' · ')}
                        </small>
                      </span>
                      <ArrowUpRight size={14} aria-hidden="true" />
                    </button>
                  )
                })}
              </div>
            </section>
          )}

          {/* In-app merged notifications (always visible even when system notifications are off) */}
          {notifications.length > 0 && (
            <section className="wb-today-card">
              <div className="wb-today-card-head">
                <div className="wb-today-card-title">
                  <Bell size={15} aria-hidden="true" />
                  <span>更新通知</span>
                  {unreadNotifs.length > 0 && (
                    <StatusBadge tone="blue">{unreadNotifs.length}</StatusBadge>
                  )}
                </div>
                <button
                  type="button"
                  className="wb-today-link"
                  onClick={() => onNavigate('#/settings')}
                >
                  <span>通知设置</span>
                </button>
              </div>
              <div className="wb-today-list">
                {notifications.slice(0, 6).map(item => {
                  const unread = isNotifUnread(item)
                  const headline = item.title || item.message || '课堂更新'
                  const ts = item.updated_at || item.created_at
                  return (
                    <button
                      key={item.id}
                      type="button"
                      className="wb-today-row is-clickable"
                      onClick={() => void handleOpenNotification(item)}
                    >
                      <span className={`wb-today-dot ${unread ? 'is-unread' : ''}`} aria-hidden="true" />
                      <span className="wb-today-main">
                        <strong>{headline}</strong>
                        <small>
                          {[item.body, ts ? formatShortDate(ts) : ''].filter(Boolean).join(' · ')}
                        </small>
                      </span>
                      <ArrowUpRight size={13} aria-hidden="true" />
                    </button>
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
