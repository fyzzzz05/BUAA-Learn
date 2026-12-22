import {useMemo, useState} from 'react'
import {ArrowUpRight, BookOpen, Library, LogIn, Package, RefreshCw, Search} from 'lucide-react'
import {useApp} from '@/app/store'
import {courseHref, packHref} from '@/app/router'
import {EmptyState, PageHeader, SkeletonBlock, StatusBadge} from '@/shared/ui/workbench'
import {termLabel} from '@/features/timetable/model'

export function CoursesPage({onNavigate}: {onNavigate: (href: string) => void}) {
  const {state, loading, login, enqueueAction} = useApp()
  const [query, setQuery] = useState('')

  const courses = state?.courses ?? []
  const syncing = Boolean(
    state?.jobs.some(
      j =>
        (j.kind === 'sync' || j.kind === 'course-sync' || j.kind === 'batch-fetch') &&
        (j.status === 'queued' || j.status === 'running'),
    ),
  )

  const filtered = useMemo(() => {
    const q = query.trim().toLocaleLowerCase()
    if (!q) return courses
    return courses.filter(c =>
      `${c.name} ${c.teachers ?? ''} ${c.code ?? ''}`.toLocaleLowerCase().includes(q),
    )
  }, [courses, query])

  const semesterText = state?.semester?.id ? termLabel(state.semester.id) : ''

  if (loading && !state) {
    return (
      <div className="wb-page">
        <div className="wb-page-header">
          <SkeletonBlock className="h-8 w-40" />
          <SkeletonBlock className="h-9 w-32" />
        </div>
        <div className="wb-courses-grid">
          {Array.from({length: 6}).map((_, idx) => (
            <SkeletonBlock key={idx} className="h-44 w-full" />
          ))}
        </div>
      </div>
    )
  }

  return (
    <div className="wb-page">
      <PageHeader
        title="本学期课程"
        meta={semesterText ? <span className="wb-subtitle">{semesterText}</span> : undefined}
        actions={
          <button
            type="button"
            className="wb-btn wb-btn-secondary"
            disabled={!state?.auth.logged_in || syncing}
            onClick={() => void enqueueAction('/sync', '正在刷新课程…')}
          >
            <RefreshCw size={14} className={syncing ? 'wb-spin' : undefined} aria-hidden="true" />
            <span>{syncing ? '刷新中…' : '刷新课程'}</span>
          </button>
        }
      />

      {!state?.auth.logged_in && courses.length > 0 && (
        <div className="wb-alert wb-alert-blue">
          <span>当前展示本地缓存课程；登录北航 SSO 后可同步新课次与回放材料。</span>
          <button type="button" className="wb-btn wb-btn-secondary wb-btn-sm" onClick={() => void login()}>
            登录 SSO
          </button>
        </div>
      )}

      {courses.length === 0 ? (
        <EmptyState
          icon={<Library size={28} />}
          title="还没有本学期课程"
          description={
            state?.auth.logged_in
              ? '同步学校课程目录后，即可按课程查看智学课堂速览与复习材料。'
              : '登录北航统一身份认证以拉取本学期课程列表。'
          }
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
      ) : (
        <>
          <div className="wb-filter-bar">
            <div className="wb-search-input">
              <Search size={15} aria-hidden="true" />
              <input
                type="search"
                value={query}
                onChange={e => setQuery(e.target.value)}
                placeholder="搜索课程名、教师或课程编号"
                aria-label="搜索课程"
              />
            </div>
            <span className="wb-filter-count">
              {query.trim() ? `匹配 ${filtered.length} / ${courses.length} 门` : `共 ${courses.length} 门课程`}
            </span>
          </div>

          {filtered.length === 0 ? (
            <EmptyState
              compact
              icon={<Search size={24} />}
              title="没有匹配的课程"
              action={
                <button type="button" className="wb-btn wb-btn-secondary" onClick={() => setQuery('')}>
                  清空搜索
                </button>
              }
            />
          ) : (
            <div className="wb-courses-grid">
              {filtered.map(course => {
                const count = course.recording_count
                return (
                  <button
                    key={course.id}
                    type="button"
                    className="wb-course-card"
                    onClick={() => onNavigate(courseHref(course.id))}
                  >
                    <div className="wb-course-card-top">
                      <span className="wb-course-icon" aria-hidden="true">
                        <BookOpen size={17} />
                      </span>
                      <ArrowUpRight size={16} className="wb-course-arrow" aria-hidden="true" />
                    </div>
                    <h2 className="wb-course-title">{course.name}</h2>
                    {course.teachers && <p className="wb-course-teacher">{course.teachers}</p>}
                    <div className="wb-course-card-foot">
                      {count == null ? (
                        <StatusBadge tone="neutral">尚未同步课次</StatusBadge>
                      ) : count > 0 ? (
                        <StatusBadge tone="blue">{count} 节回放</StatusBadge>
                      ) : (
                        <StatusBadge tone="neutral">暂无回放</StatusBadge>
                      )}
                      <span
                        role="link"
                        tabIndex={0}
                        className="wb-course-pack-link"
                        onClick={e => {
                          e.stopPropagation()
                          onNavigate(packHref(course.id))
                        }}
                        onKeyDown={e => {
                          if (e.key === 'Enter' || e.key === ' ') {
                            e.preventDefault()
                            e.stopPropagation()
                            onNavigate(packHref(course.id))
                          }
                        }}
                      >
                        <Package size={13} aria-hidden="true" />
                        <span>资料包</span>
                      </span>
                    </div>
                  </button>
                )
              })}
            </div>
          )}
        </>
      )}
    </div>
  )
}
