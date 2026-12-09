import {useMemo, useState} from 'react'
import {ArrowUpRight, Bell, CheckSquare, NotebookPen} from 'lucide-react'
import {useApp} from '@/app/store'
import {courseHref} from '@/app/router'
import {Checkbox} from '@/shared/ui/checkbox'
import {SearchSelect, type SelectOption} from '@/shared/ui/search-select'
import {
  EmptyState,
  PageHeader,
  SegmentedTabs,
  SkeletonBlock,
  StatusBadge,
} from '@/shared/ui/workbench'

type TaskTab = 'todo' | 'done' | 'notices'

export function TasksPage({onNavigate}: {onNavigate: (href: string) => void}) {
  const {state, loading, toggleTask} = useApp()
  const [tab, setTab] = useState<TaskTab>('todo')
  const [courseFilter, setCourseFilter] = useState('all')

  const tasks = state?.tasks ?? []
  const notices = state?.notices ?? []

  const courseOptions = useMemo<SelectOption[]>(() => {
    const map = new Map<string, string>()
    for (const t of tasks) map.set(t.course_id, t.course_name)
    for (const n of notices) map.set(n.course_id, n.course_name)
    return [
      {value: 'all', label: '全部课程'},
      ...[...map.entries()].map(([id, name]) => ({value: id, label: name})),
    ]
  }, [tasks, notices])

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

  const todoCount = tasks.filter(t => !t.done).length
  const doneCount = tasks.filter(t => t.done).length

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
      <PageHeader
        title="作业与事项"
        meta={
          todoCount > 0 ? (
            <StatusBadge tone="blue">{todoCount} 项待完成</StatusBadge>
          ) : undefined
        }
      />

      <div className="wb-tasks-toolbar">
        <SegmentedTabs<TaskTab>
          id="tasks-tabs"
          value={tab}
          onChange={setTab}
          ariaLabel="作业与事项分类"
          options={[
            {value: 'todo', label: '待完成作业', count: todoCount},
            {value: 'done', label: '已完成', count: doneCount},
            {value: 'notices', label: '重要事项', count: notices.length},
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

      {tab === 'notices' ? (
        filteredNotices.length === 0 ? (
          <EmptyState
            compact
            icon={<Bell size={24} />}
            title="暂无重要事项"
            description="生成课堂笔记后，老师提到的考试安排与考核调整会自动汇总到这里。"
          />
        ) : (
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
        )
      ) : filteredTasks.length === 0 ? (
        <EmptyState
          compact
          icon={tab === 'todo' ? <CheckSquare size={24} /> : <NotebookPen size={24} />}
          title={tab === 'todo' ? '当前没有待完成作业' : '还没有已勾选的作业'}
          description={
            tab === 'todo'
              ? '生成课堂时间轴笔记后，老师布置的作业会自动汇总于此。'
              : undefined
          }
        />
      ) : (
        <div className="wb-surface-list">
          {filteredTasks.map(task => (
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
                  {task.deadline && (
                    <span className="wb-deadline-tag">截止：{task.deadline}</span>
                  )}
                </div>
              </label>
              <button
                type="button"
                className="wb-amber-pill"
                onClick={() => onNavigate(courseHref(task.course_id, task.lesson_id))}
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
}
