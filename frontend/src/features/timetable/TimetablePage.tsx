import {useMemo, useState, type CSSProperties} from 'react'
import {
  ArrowRight,
  CalendarDays,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Clock,
  LogIn,
  MapPin,
  MessageCircle,
  RefreshCw,
  User,
} from 'lucide-react'
import {useApp} from '@/app/store'
import {assistantHref, courseHref} from '@/app/router'
import {SearchSelect} from '@/shared/ui/search-select'
import {
  EmptyState,
  PageHeader,
  SegmentedTabs,
  SkeletonBlock,
  SlideOverDrawer,
  StatusBadge,
} from '@/shared/ui/workbench'
import {
  allocateCourseColors,
  dayNames,
  localClock,
  position,
  shortDate,
  termLabel,
  type CourseEntry,
} from './model'
import {timetableView} from './web-model'

const HOUR_HEIGHT = 64

export function TimetablePage({onNavigate}: {onNavigate: (href: string) => void}) {
  const {state, loading, login, enqueueAction} = useApp()
  const [selectedWeek, setSelectedWeek] = useState<number | null>(null)
  const [viewMode, setViewMode] = useState<'weekdays' | 'full'>('weekdays')
  const [selectedEntry, setSelectedEntry] = useState<CourseEntry | null>(null)

  const courses = state?.courses ?? []
  const timetable = state?.timetable ?? {rows: []}
  const syncing = Boolean(
    state?.jobs.some(
      j =>
        (j.kind === 'timetable' || j.kind === 'timetable-sync' || j.kind === 'sync') &&
        (j.status === 'queued' || j.status === 'running'),
    ),
  )

  const view = useMemo(
    () => timetableView(timetable, courses, selectedWeek),
    [timetable, courses, selectedWeek],
  )

  const colorMap = useMemo(() => allocateCourseColors(view.courseKeys), [view.courseKeys])
  const clock = localClock()
  const visibleDays = viewMode === 'weekdays' ? 5 : 7
  const visibleDates = view.dates.slice(0, visibleDays)
  const hours = Array.from({length: view.lastHour - view.firstHour}, (_, i) => view.firstHour + i)
  const weekendCount = useMemo(
    () => view.entries.filter(e => view.dates.slice(5).includes(e.date)).length,
    [view.entries, view.dates],
  )
  const timedEntries = view.entries.filter(e => e.start !== null && e.end !== null)
  const unknownEntries = view.entries.filter(e => e.start === null || e.end === null)

  const semesterText = state?.semester?.id ? termLabel(state.semester.id) : ''

  if (loading && !state) {
    return (
      <div className="wb-page">
        <div className="wb-page-header">
          <div className="wb-skeleton-stack">
            <SkeletonBlock className="h-8 w-36" />
            <SkeletonBlock className="h-4 w-48" />
          </div>
          <SkeletonBlock className="h-9 w-28" />
        </div>
        <div className="wb-tt-skeleton">
          <SkeletonBlock className="h-10 w-72" />
          <SkeletonBlock className="h-[520px] w-full" />
        </div>
      </div>
    )
  }

  const hasAnySchedule = timetable.rows.length > 0 || courses.length > 0

  return (
    <div className="wb-page wb-timetable-page">
      <PageHeader
        title="课程表"
        meta={semesterText ? <span className="wb-subtitle">{semesterText}</span> : undefined}
        actions={
          <>
            {timetable.rows.length > 0 && (
              <StatusBadge tone={view.fullSemester ? 'green' : 'amber'}>
                <CheckCircle2 size={13} aria-hidden="true" />
                {view.fullSemester ? '整学期已同步' : '已同步本周'}
              </StatusBadge>
            )}
            <button
              type="button"
              className="wb-btn wb-btn-primary"
              disabled={!state?.auth.logged_in || syncing}
              onClick={() => void enqueueAction('/timetable/sync', '正在同步最新课表…')}
            >
              <RefreshCw size={14} className={syncing ? 'wb-spin' : undefined} aria-hidden="true" />
              <span>{syncing ? '同步中…' : '同步课表'}</span>
            </button>
          </>
        }
      />

      {!hasAnySchedule ? (
        <EmptyState
          icon={<CalendarDays size={28} />}
          title="尚未同步本学期课程表"
          description={
            state?.auth.logged_in
              ? '点击同步课表，按周浏览课程并直达任意课次回放。'
              : '登录北航 SSO 账号后即可同步本学期课表与课堂回放。'
          }
          action={
            state?.auth.logged_in ? (
              <button
                type="button"
                className="wb-btn wb-btn-primary"
                onClick={() => void enqueueAction('/timetable/sync', '正在同步最新课表…')}
              >
                <RefreshCw size={15} aria-hidden="true" />
                <span>同步课表</span>
              </button>
            ) : (
              <button type="button" className="wb-btn wb-btn-primary" onClick={() => void login()}>
                <LogIn size={15} aria-hidden="true" />
                <span>登录北航 SSO</span>
              </button>
            )
          }
        />
      ) : (
        <>
          <div className="wb-tt-toolbar">
            <div className="wb-tt-nav">
              <button
                type="button"
                className="wb-btn wb-btn-secondary wb-btn-icon"
                disabled={view.week <= 1}
                onClick={() => setSelectedWeek(Math.max(1, view.week - 1))}
                aria-label="上一周"
              >
                <ChevronLeft size={16} />
              </button>

              <div className="wb-tt-week-select">
                <SearchSelect
                  id="timetable-week-select"
                  name="week"
                  label="选择周次"
                  placeholder="选择周次"
                  value={String(view.week)}
                  options={view.weekOptions}
                  resetSearchOnClose
                  onChange={val => {
                    const num = Number(val)
                    if (Number.isInteger(num) && num >= 1) setSelectedWeek(num)
                  }}
                />
              </div>

              <button
                type="button"
                className="wb-btn wb-btn-secondary wb-btn-icon"
                disabled={view.week >= view.weeks}
                onClick={() => setSelectedWeek(Math.min(view.weeks, view.week + 1))}
                aria-label="下一周"
              >
                <ChevronRight size={16} />
              </button>

              <span className="wb-tt-range">
                {shortDate(view.dates[0])} – {shortDate(view.dates[6])}
              </span>

              <span className="wb-tt-parity">{view.week % 2 === 0 ? '双周' : '单周'}</span>

              {view.currentWeek !== null && view.week !== view.currentWeek && (
                <button
                  type="button"
                  className="wb-btn wb-btn-ghost wb-btn-sm"
                  onClick={() => setSelectedWeek(view.currentWeek)}
                >
                  回到本周
                </button>
              )}
            </div>

            <div className="wb-tt-toolbar-right">
              {viewMode === 'weekdays' && weekendCount > 0 && (
                <button
                  type="button"
                  className="wb-btn wb-btn-ghost wb-btn-sm"
                  onClick={() => setViewMode('full')}
                >
                  周末有 {weekendCount} 节课
                </button>
              )}
              <SegmentedTabs
                id="tt-view"
                value={viewMode}
                onChange={setViewMode}
                ariaLabel="课表视图切换"
                options={[
                  {value: 'weekdays', label: '工作日'},
                  {value: 'full', label: '完整周'},
                ]}
              />
            </div>
          </div>

          <div className={`wb-tt-card ${viewMode === 'full' ? 'is-full-week' : ''}`}>
            <div
              className="wb-tt-board"
              style={
                {
                  '--days': visibleDays,
                  '--hour-height': `${HOUR_HEIGHT}px`,
                } as CSSProperties
              }
            >
              <div className="wb-tt-days">
                <div className="wb-tt-time-head">时间</div>
                {visibleDates.map((dateStr, idx) => {
                  const isToday = dateStr === clock.date
                  return (
                    <div key={dateStr} className={`wb-tt-day ${isToday ? 'is-today' : ''}`}>
                      <span>{dayNames[idx]}</span>
                      <strong>{Number(dateStr.slice(8, 10))}</strong>
                    </div>
                  )
                })}
              </div>

              <div
                className="wb-tt-grid"
                style={{height: `${hours.length * HOUR_HEIGHT}px`}}
              >
                <div className="wb-tt-time-rail" aria-hidden="true">
                  {hours.map((hour, i) => (
                    <time key={hour} style={{top: `${i * HOUR_HEIGHT}px`}}>
                      {String(hour).padStart(2, '0')}:00
                    </time>
                  ))}
                </div>

                {visibleDates.map(dateStr => {
                  const isToday = dateStr === clock.date
                  const dayEntries = timedEntries.filter(e => e.date === dateStr)
                  const showNow =
                    isToday &&
                    clock.minutes >= view.firstHour * 60 &&
                    clock.minutes <= view.lastHour * 60
                  const nowTop = ((clock.minutes - view.firstHour * 60) * HOUR_HEIGHT) / 60

                  return (
                    <div
                      key={dateStr}
                      className={`wb-tt-col ${isToday ? 'is-today' : ''}`}
                    >
                      {showNow && (
                        <div className="wb-tt-now" style={{top: `${nowTop}px`}} aria-hidden="true">
                          <span />
                          <i />
                        </div>
                      )}
                      {dayEntries.map(entry => {
                        const rect = position(entry, view.firstHour, HOUR_HEIGHT)
                        const color = colorMap[entry.code || entry.courseID || entry.name] || '#266094'
                        const widthPct = 100 / Math.max(1, entry.lanes)
                        const leftPct = entry.lane * widthPct
                        const compact = rect.height < 64
                        return (
                          <button
                            key={entry.id}
                            type="button"
                            className={`wb-tt-course ${compact ? 'is-compact' : ''} ${!entry.courseID ? 'is-unlinked' : ''}`}
                            style={
                              {
                                '--course-color': color,
                                top: `${rect.top}px`,
                                height: `${rect.height}px`,
                                left: `calc(${leftPct}% + 4px)`,
                                width: `calc(${widthPct}% - 8px)`,
                              } as CSSProperties
                            }
                            onClick={() => setSelectedEntry(entry)}
                          >
                            <strong>{entry.name}</strong>
                            <span className="wb-tt-course-time">{entry.time}</span>
                            {entry.room && <span className="wb-tt-course-room">{entry.room}</span>}
                          </button>
                        )
                      })}
                    </div>
                  )
                })}

                {timedEntries.filter(e => visibleDates.includes(e.date)).length === 0 && (
                  <div className="wb-tt-week-empty">第 {view.week} 周暂无已排课程</div>
                )}
              </div>
            </div>
          </div>

          {unknownEntries.length > 0 && (
            <div className="wb-tt-unknown">
              <span>未标明节次的课程</span>
              {unknownEntries.map(item => (
                <button
                  key={item.id}
                  type="button"
                  className="wb-btn wb-btn-secondary wb-btn-sm"
                  onClick={() => setSelectedEntry(item)}
                >
                  {item.name}
                </button>
              ))}
            </div>
          )}
        </>
      )}

      <SlideOverDrawer
        open={Boolean(selectedEntry)}
        onClose={() => setSelectedEntry(null)}
        badge={<StatusBadge tone="blue">第 {view.week} 周</StatusBadge>}
        title={selectedEntry?.name || ''}
        subtitle={selectedEntry?.code || undefined}
        footer={
          selectedEntry?.courseID ? (
            <div className="wb-drawer-actions">
              <button
                type="button"
                className="wb-btn wb-btn-primary wb-btn-full"
                onClick={() => {
                  const id = selectedEntry.courseID
                  setSelectedEntry(null)
                  onNavigate(courseHref(id))
                }}
              >
                <span>进入课次工作台</span>
                <ArrowRight size={15} aria-hidden="true" />
              </button>
              <button
                type="button"
                className="wb-btn wb-btn-secondary wb-btn-full"
                onClick={() => {
                  const id = selectedEntry.courseID
                  setSelectedEntry(null)
                  onNavigate(assistantHref(`course:${id}`))
                }}
              >
                <MessageCircle size={15} aria-hidden="true" />
                <span>向学习助手提问</span>
              </button>
            </div>
          ) : undefined
        }
      >
        {selectedEntry && (
          <dl className="wb-detail-dl">
            <div>
              <dt>
                <Clock size={14} aria-hidden="true" />
                <span>时间</span>
              </dt>
              <dd>
                {shortDate(selectedEntry.date)} · {selectedEntry.time}
              </dd>
            </div>
            {selectedEntry.room && (
              <div>
                <dt>
                  <MapPin size={14} aria-hidden="true" />
                  <span>地点</span>
                </dt>
                <dd>{selectedEntry.room}</dd>
              </div>
            )}
            {selectedEntry.teachers && (
              <div>
                <dt>
                  <User size={14} aria-hidden="true" />
                  <span>教师</span>
                </dt>
                <dd>{selectedEntry.teachers}</dd>
              </div>
            )}
          </dl>
        )}
        {selectedEntry && !selectedEntry.courseID && (
          <div className="wb-alert wb-alert-amber">
            该课程暂未匹配到本地课程记录，可先同步本学期课程后再查看回放。
          </div>
        )}
      </SlideOverDrawer>
    </div>
  )
}
