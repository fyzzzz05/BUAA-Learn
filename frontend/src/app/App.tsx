import {Component, useMemo, type ReactNode} from 'react'
import {AlertTriangle, BookOpen} from 'lucide-react'
import {AppProvider, useApp} from './store'
import {useRoute} from './router'
import {AppShell} from '@/features/navigation/AppShell'
import {LoginScreen} from '@/features/auth/LoginScreen'
import {TodayPage} from '@/features/today/TodayPage'
import {TimetablePage} from '@/features/timetable/TimetablePage'
import {CoursesPage} from '@/features/courses/CoursesPage'
import {LibraryPage} from '@/features/library/LibraryPage'
import {CoursePackPage} from '@/features/pack/CoursePackPage'
import {SearchPage} from '@/features/search/SearchPage'
import {LessonWorkspacePage} from '@/features/lesson-workspace/LessonWorkspacePage'
import {AssistantPage} from '@/features/assistant/AssistantPage'
import {TasksPage} from '@/features/tasks/TasksPage'
import {AutomationsPage} from '@/features/automations/AutomationsPage'
import {JobsPage} from '@/features/jobs/JobsPage'
import {SettingsPage} from '@/features/settings/SettingsPage'
import {EmptyState} from '@/shared/ui/workbench'

class AppErrorBoundary extends Component<
  {children: ReactNode},
  {error: Error | null}
> {
  state: {error: Error | null} = {error: null}

  static getDerivedStateFromError(error: Error) {
    return {error}
  }

  render() {
    if (this.state.error) {
      return (
        <div className="wb-page">
          <EmptyState
            icon={<AlertTriangle size={28} />}
            title="页面渲染出现异常"
            description={this.state.error.message}
            action={
              <button
                type="button"
                className="wb-btn wb-btn-primary"
                onClick={() => {
                  this.setState({error: null})
                  window.location.hash = '#/timetable'
                }}
              >
                返回课程表
              </button>
            }
          />
        </div>
      )
    }
    return this.props.children
  }
}

const PAGE_TITLES: Record<string, string> = {
  today: '今日',
  timetable: '课程表',
  search: '全学期搜索',
  assistant: '学习助手',
  courses: '本学期课程',
  library: '学习空间',
  pack: 'AI 资料包',
  tasks: '作业与事项',
  automations: '课程自动化',
  jobs: '任务状态',
  settings: '模型与设置',
}

function RoutedApp() {
  const {route, navigate} = useRoute()
  const {state, loading, error, refresh, offlineMode} = useApp()

  const breadcrumb = useMemo(() => {
    if (route.page === 'course' && route.courseId) {
      const course = state?.courses.find(c => c.id === route.courseId)
      return course?.name || '课次工作台'
    }
    return PAGE_TITLES[route.page] || '课程表'
  }, [route.page, route.courseId, state?.courses])

  if (loading && !state) {
    return (
      <main className="wb-boot-screen" aria-busy="true" aria-label="正在启动 BUAA Learn">
        <div className="wb-login-brand">
          <span className="wb-login-brand-emblem" aria-hidden="true">
            <BookOpen size={22} />
          </span>
          <span className="wb-login-brand-name">
            BUAA <em>Learn</em>
          </span>
        </div>
      </main>
    )
  }

  if (error && !state) {
    return (
      <main className="wb-boot-screen">
        <div className="wb-boot-error">
          <EmptyState
            icon={<AlertTriangle size={28} />}
            title="无法连接本地学习服务"
            description={error}
            action={
              <button type="button" className="wb-btn wb-btn-primary" onClick={() => void refresh()}>
                重新连接
              </button>
            }
          />
        </div>
      </main>
    )
  }

  if (state && !state.auth.logged_in && !offlineMode) {
    return <LoginScreen />
  }

  return (
    <AppShell route={route} breadcrumb={breadcrumb} onNavigate={navigate}>
      <AppErrorBoundary>
        {route.page === 'today' ? (
          <TodayPage onNavigate={navigate} />
        ) : route.page === 'timetable' ? (
          <TimetablePage onNavigate={navigate} />
        ) : route.page === 'search' ? (
          <SearchPage initialQuery={route.query} onNavigate={navigate} />
        ) : route.page === 'courses' ? (
          <CoursesPage onNavigate={navigate} />
        ) : route.page === 'library' ? (
          <LibraryPage key={state?.auth.profile.owner} />
        ) : route.page === 'pack' ? (
          <CoursePackPage courseId={route.courseId} onNavigate={navigate} />
        ) : route.page === 'course' && route.courseId ? (
          <LessonWorkspacePage
            key={JSON.stringify([state?.auth.profile.owner, route.courseId])}
            courseId={route.courseId}
            lessonId={route.lessonId}
            initialTime={route.seekTime}
            onNavigate={navigate}
          />
        ) : route.page === 'assistant' ? (
          <AssistantPage
            initialScope={route.scope}
            initialLessonId={route.lessonId}
            initialRange={route.replayRange}
            onNavigate={navigate}
          />
        ) : route.page === 'tasks' ? (
          <TasksPage onNavigate={navigate} />
        ) : route.page === 'automations' ? (
          <AutomationsPage />
        ) : route.page === 'jobs' ? (
          <JobsPage initialTab={route.subTab} onNavigate={navigate} />
        ) : (
          <SettingsPage initialTab={route.subTab} />
        )}
      </AppErrorBoundary>
    </AppShell>
  )
}

export function App() {
  return (
    <AppProvider>
      <RoutedApp />
    </AppProvider>
  )
}
