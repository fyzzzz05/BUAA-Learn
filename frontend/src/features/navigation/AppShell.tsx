import {useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode} from 'react'
import {AnimatePresence, motion} from 'motion/react'
import {
  BookOpen,
  CalendarDays,
  CircleUserRound,
  Clock3,
  CornerDownLeft,
  Library,
  LogIn,
  LogOut,
  MessageCircle,
  NotebookPen,
  Search,
  Settings2,
  Timer,
} from 'lucide-react'
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarProvider,
  SidebarTrigger,
  useSidebar,
} from '@/shared/ui/sidebar'
import {TooltipProvider} from '@/shared/ui/tooltip'
import {useApp} from '@/app/store'
import {courseHref, type ParsedRoute} from '@/app/router'
import {ToastViewport} from '@/shared/ui/workbench'

const MAIN_NAV = [
  {id: 'timetable', href: '#/timetable', label: '课程表', icon: CalendarDays},
  {id: 'assistant', href: '#/assistant', label: '学习助手', icon: MessageCircle},
  {id: 'courses', href: '#/courses', label: '本学期课程', icon: Library},
  {id: 'tasks', href: '#/tasks', label: '作业与事项', icon: NotebookPen},
  {id: 'automations', href: '#/automations', label: '课程自动化', icon: Timer},
] as const

const MOBILE_TAB_NAV = [
  {id: 'timetable', href: '#/timetable', label: '课表', icon: CalendarDays},
  {id: 'courses', href: '#/courses', label: '课程', icon: Library},
  {id: 'assistant', href: '#/assistant', label: '助手', icon: MessageCircle},
  {id: 'tasks', href: '#/tasks', label: '作业', icon: NotebookPen},
] as const

const BOTTOM_NAV = [
  {id: 'jobs', href: '#/jobs', label: '任务状态', icon: Clock3},
  {id: 'settings', href: '#/settings', label: '模型与设置', icon: Settings2},
] as const

function CommandPalette({
  open,
  onClose,
  onNavigate,
}: {
  open: boolean
  onClose: () => void
  onNavigate: (href: string) => void
}) {
  const {state} = useApp()
  const [query, setQuery] = useState('')
  const [selected, setSelected] = useState(0)
  const inputRef = useRef<HTMLInputElement>(null)

  const items = useMemo(() => {
    const pages = [...MAIN_NAV, ...BOTTOM_NAV].map(p => ({
      id: `page:${p.id}`,
      group: '页面',
      label: p.label,
      meta: '',
      href: p.href,
      icon: p.icon,
    }))
    const courses = (state?.courses ?? []).map(c => ({
      id: `course:${c.id}`,
      group: '本学期课程',
      label: c.name,
      meta: [c.teachers, c.code].filter(Boolean).join(' · '),
      href: courseHref(c.id),
      icon: BookOpen,
    }))
    const all = [...pages, ...courses]
    const q = query.trim().toLocaleLowerCase()
    if (!q) return all
    return all.filter(
      item =>
        item.label.toLocaleLowerCase().includes(q) ||
        item.meta.toLocaleLowerCase().includes(q),
    )
  }, [state?.courses, query])

  useEffect(() => {
    if (open) {
      setQuery('')
      setSelected(0)
      requestAnimationFrame(() => inputRef.current?.focus())
    }
  }, [open])

  useEffect(() => {
    if (selected >= items.length) setSelected(0)
  }, [items.length, selected])

  function handleKeyDown(e: React.KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault()
      onClose()
    } else if (e.key === 'ArrowDown') {
      e.preventDefault()
      setSelected(i => (items.length ? (i + 1) % items.length : 0))
    } else if (e.key === 'ArrowUp') {
      e.preventDefault()
      setSelected(i => (items.length ? (i - 1 + items.length) % items.length : 0))
    } else if (e.key === 'Enter' && items[selected]) {
      e.preventDefault()
      onNavigate(items[selected].href)
      onClose()
    }
  }

  return (
    <AnimatePresence>
      {open && (
        <>
          <motion.div
            className="wb-cmd-backdrop"
            initial={{opacity: 0}}
            animate={{opacity: 1}}
            exit={{opacity: 0}}
            transition={{duration: 0.14}}
            onClick={onClose}
            aria-hidden="true"
          />
          <motion.div
            role="dialog"
            aria-modal="true"
            aria-label="快速跳转"
            className="wb-cmd-dialog"
            initial={{opacity: 0, y: -10, scale: 0.98}}
            animate={{opacity: 1, y: 0, scale: 1}}
            exit={{opacity: 0, y: -8, scale: 0.98}}
            transition={{duration: 0.16, ease: [0.16, 1, 0.3, 1]}}
            onKeyDown={handleKeyDown}
          >
            <div className="wb-cmd-input-wrap">
              <Search size={16} className="wb-cmd-search-icon" aria-hidden="true" />
              <input
                ref={inputRef}
                type="search"
                value={query}
                onChange={e => {
                  setQuery(e.target.value)
                  setSelected(0)
                }}
                placeholder="搜索页面或课程名称…"
                aria-label="搜索页面或课程"
              />
              <kbd className="wb-kbd">Esc</kbd>
            </div>
            <div className="wb-cmd-list" role="listbox">
              {items.length === 0 ? (
                <div className="wb-cmd-empty">没有找到匹配的页面或课程</div>
              ) : (
                items.map((item, idx) => {
                  const Icon = item.icon
                  const isActive = idx === selected
                  return (
                    <button
                      key={item.id}
                      type="button"
                      role="option"
                      aria-selected={isActive}
                      className={`wb-cmd-item ${isActive ? 'is-active' : ''}`}
                      onMouseEnter={() => setSelected(idx)}
                      onClick={() => {
                        onNavigate(item.href)
                        onClose()
                      }}
                    >
                      <Icon size={16} aria-hidden="true" />
                      <span className="wb-cmd-item-text">
                        <strong>{item.label}</strong>
                        {item.meta && <small>{item.meta}</small>}
                      </span>
                      <span className="wb-cmd-item-group">{item.group}</span>
                      {isActive && <CornerDownLeft size={13} className="wb-cmd-enter" aria-hidden="true" />}
                    </button>
                  )
                })
              )}
            </div>
          </motion.div>
        </>
      )}
    </AnimatePresence>
  )
}

function ShellInner({
  route,
  breadcrumb,
  topbarExtra,
  onNavigate,
  children,
}: {
  route: ParsedRoute
  breadcrumb: string
  topbarExtra?: ReactNode
  onNavigate: (href: string) => void
  children: ReactNode
}) {
  const {state, recentCourseIds, toasts, dismissToast, commandOpen, setCommandOpen, login, logout} = useApp()
  const {state: sidebarState, isMobile, setOpenMobile} = useSidebar()

  useEffect(() => {
    setCommandOpen(false)
  }, [route.page, route.courseId, route.lessonId, setCommandOpen])

  const activeNav = route.page === 'course' ? 'courses' : route.page
  const pendingTaskCount = useMemo(
    () => (state?.tasks ?? []).filter(t => !t.done && !t.superseded).length,
    [state?.tasks],
  )
  const activeJob = useMemo(
    () => (state?.jobs ?? []).find(j => j.status === 'running' || j.status === 'queued') ?? null,
    [state?.jobs],
  )
  const recentCourses = useMemo(() => {
    const byId = new Map((state?.courses ?? []).map(c => [c.id, c]))
    return recentCourseIds
      .map(id => byId.get(id))
      .filter((c): c is NonNullable<typeof c> => Boolean(c))
  }, [state?.courses, recentCourseIds])

  const auth = state?.auth
  const userName = auth?.profile?.name || (auth?.logged_in ? '北航同学' : '未登录')
  const isFullViewport = route.page === 'assistant' || route.page === 'course'

  return (
    <div className={`wb-app-shell ${isFullViewport ? 'is-full-viewport' : ''}`}>
      <a className="wb-skip-link" href="#main">
        跳到主要内容
      </a>

      <div className="buaa-navigation">
        <Sidebar collapsible="icon">
          <SidebarHeader>
            <SidebarMenu>
              <SidebarMenuItem>
                <SidebarMenuButton
                  size="lg"
                  tooltip="BUAA Learn"
                  render={
                    <a
                      href="#/timetable"
                      aria-label="BUAA Learn 课程表"
                      onClick={() => setOpenMobile(false)}
                    />
                  }
                >
                  <BookOpen />
                  <span className="nav-brand">
                    <span className="nav-brand-university">BUAA</span>{' '}
                    <span className="nav-brand-learn">Learn</span>
                  </span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            </SidebarMenu>
          </SidebarHeader>

          <SidebarContent>
            <SidebarGroup>
              <SidebarMenu>
                {MAIN_NAV.map(link => {
                  const Icon = link.icon
                  const isActive = activeNav === link.id
                  return (
                    <SidebarMenuItem key={link.id}>
                      <SidebarMenuButton
                        isActive={isActive}
                        tooltip={link.label}
                        render={
                          <a
                            href={link.href}
                            aria-current={isActive ? 'page' : undefined}
                            onClick={() => setOpenMobile(false)}
                          />
                        }
                      >
                        <Icon />
                        <span>{link.label}</span>
                      </SidebarMenuButton>
                      {link.id === 'tasks' && pendingTaskCount > 0 && (
                        <SidebarMenuBadge>{pendingTaskCount}</SidebarMenuBadge>
                      )}
                    </SidebarMenuItem>
                  )
                })}
              </SidebarMenu>
            </SidebarGroup>

            {(sidebarState === 'expanded' || isMobile) && recentCourses.length > 0 && (
              <SidebarGroup>
                <SidebarGroupLabel>最近学习</SidebarGroupLabel>
                <SidebarMenu>
                  {recentCourses.map(c => {
                    const activeCourse = route.page === 'course' && route.courseId === c.id
                    return (
                      <SidebarMenuItem key={c.id}>
                        <SidebarMenuButton
                          isActive={activeCourse}
                          render={
                            <a
                              href={courseHref(c.id)}
                              onClick={() => setOpenMobile(false)}
                            />
                          }
                        >
                          <span className="truncate">{c.name}</span>
                        </SidebarMenuButton>
                      </SidebarMenuItem>
                    )
                  })}
                </SidebarMenu>
              </SidebarGroup>
            )}
          </SidebarContent>

          <SidebarFooter>
            <SidebarMenu>
              {BOTTOM_NAV.map(link => {
                const Icon = link.icon
                const isActive = activeNav === link.id
                return (
                  <SidebarMenuItem key={link.id}>
                    <SidebarMenuButton
                      isActive={isActive}
                      tooltip={link.label}
                      render={
                        <a
                          href={link.href}
                          aria-current={isActive ? 'page' : undefined}
                          onClick={() => setOpenMobile(false)}
                        />
                      }
                    >
                      <Icon />
                      <span>{link.label}</span>
                    </SidebarMenuButton>
                    {link.id === 'jobs' && activeJob && (
                      <SidebarMenuBadge>
                        <span className="wb-live-dot" aria-label="有运行中的任务" />
                      </SidebarMenuBadge>
                    )}
                  </SidebarMenuItem>
                )
              })}
              <SidebarMenuItem>
                <SidebarMenuButton size="lg" tooltip={userName} render={<div />}>
                  <CircleUserRound />
                  <span className="truncate">{userName}</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            </SidebarMenu>
          </SidebarFooter>
        </Sidebar>
      </div>

      <div className="wb-workspace">
        <header className="wb-topbar">
          <div className="wb-topbar-left">
            <div className="buaa-navigation">
              <SidebarTrigger
                aria-label={isMobile ? '打开导航' : sidebarState === 'expanded' ? '收起侧栏' : '展开侧栏'}
                title="切换侧栏（⌘/Ctrl+B）"
              />
            </div>
            <span className="wb-topbar-sep" aria-hidden="true" />
            <div className="wb-breadcrumb" title={breadcrumb}>
              {breadcrumb}
            </div>
          </div>

          <div className="wb-topbar-right">
            {activeJob && (
              <a href="#/jobs" className="wb-job-pill" title={activeJob.message || '后台任务运行中'}>
                <span className="wb-spinner" aria-hidden="true" />
                <span className="wb-job-pill-text">{activeJob.message || '后台处理中…'}</span>
              </a>
            )}

            <button
              type="button"
              className="wb-cmd-trigger"
              onClick={() => setCommandOpen(true)}
              aria-label="打开快速跳转"
            >
              <Search size={14} aria-hidden="true" />
              <span>跳转…</span>
              <kbd className="wb-kbd">⌘K</kbd>
            </button>

            {topbarExtra}

            {!topbarExtra && auth && (
              auth.logged_in ? (
                <button type="button" className="wb-btn wb-btn-secondary wb-btn-sm" onClick={() => void logout()}>
                  <span className="wb-conn-dot" aria-hidden="true" />
                  <LogOut size={14} aria-hidden="true" />
                  <span>断开连接</span>
                </button>
              ) : (
                <button
                  type="button"
                  className="wb-btn wb-btn-secondary wb-btn-sm"
                  disabled={auth.state === 'waiting'}
                  onClick={() => void login()}
                >
                  <LogIn size={14} aria-hidden="true" />
                  <span>{auth.state === 'waiting' ? '等待登录…' : 'SSO 登录'}</span>
                </button>
              )
            )}
          </div>
        </header>

        <main id="main" tabIndex={-1} className="wb-main-surface">
          {children}
        </main>

        {!isFullViewport && (
          <footer className="wb-app-footer">
            BUAA Learn 为本地优先的非官方学习工具，重要安排请以课堂原话为准。
          </footer>
        )}

        <nav className="wb-mobile-tabbar" aria-label="移动端主导航">
          {MOBILE_TAB_NAV.map(link => {
            const Icon = link.icon
            const isActive = activeNav === link.id
            return (
              <a
                key={link.id}
                href={link.href}
                className={`wb-mobile-tab ${isActive ? 'is-active' : ''}`}
                aria-current={isActive ? 'page' : undefined}
                onClick={() => setOpenMobile(false)}
              >
                <span className="wb-mobile-tab-icon">
                  <Icon size={19} aria-hidden="true" />
                  {link.id === 'tasks' && pendingTaskCount > 0 && (
                    <span className="wb-mobile-tab-badge">
                      {pendingTaskCount > 99 ? '99+' : pendingTaskCount}
                    </span>
                  )}
                </span>
                <span className="wb-mobile-tab-label">{link.label}</span>
              </a>
            )
          })}
        </nav>
      </div>

      <CommandPalette open={commandOpen} onClose={() => setCommandOpen(false)} onNavigate={onNavigate} />
      <ToastViewport toasts={toasts} onDismiss={dismissToast} />
    </div>
  )
}

export function AppShell(props: {
  route: ParsedRoute
  breadcrumb: string
  topbarExtra?: ReactNode
  onNavigate: (href: string) => void
  children: ReactNode
}) {
  const [open, setOpen] = useState(() => localStorage.getItem('buaa-sidebar-collapsed') !== 'true')

  return (
    <TooltipProvider>
      <SidebarProvider
        open={open}
        onOpenChange={next => {
          setOpen(next)
          localStorage.setItem('buaa-sidebar-collapsed', String(!next))
        }}
        style={{'--sidebar-width': '232px', '--sidebar-width-icon': '56px'} as CSSProperties}
      >
        <ShellInner {...props} />
      </SidebarProvider>
    </TooltipProvider>
  )
}
