import {useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode} from 'react'
import {AnimatePresence, motion} from 'motion/react'
import {
  BookOpen,
  CalendarDays,
  CircleUserRound,
  Clock3,
  CornerDownLeft,
  Download,
  FolderOpen,
  Library,
  LogIn,
  LogOut,
  MessageCircle,
  NotebookPen,
  Package,
  Plug,
  Search,
  Settings2,
  Sun,
  X,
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
import {api} from '@/app/api'
import {useApp} from '@/app/store'
import {courseHref, searchHref, settingsHref, type ParsedRoute} from '@/app/router'
import type {SearchHit, SearchResponse} from '@/app/types'
import {formatClock} from '@/shared/lib/format'
import {LoginModal} from '@/features/auth/LoginModal'
import {
  UPDATE_DISMISSED_STORAGE_KEY,
  extractReleaseSections,
  isUpdateDismissed,
} from '@/features/settings/updateCheck'
import {ToastViewport} from '@/shared/ui/workbench'

const MAIN_NAV = [
  {id: 'today', href: '#/today', label: '今日', icon: Sun},
  {id: 'timetable', href: '#/timetable', label: '课程表', icon: CalendarDays},
  {id: 'courses', href: '#/courses', label: '本学期课程', icon: Library},
  {id: 'pack', href: '#/pack', label: 'AI 资料包', icon: Package},
  {id: 'assistant', href: '#/assistant', label: '学习助手', icon: MessageCircle},
  {id: 'tasks', href: '#/tasks', label: '作业与事项', icon: NotebookPen},
] as const

const MOBILE_TAB_NAV = [
  {id: 'today', href: '#/today', label: '今日', icon: Sun},
  {id: 'timetable', href: '#/timetable', label: '课表', icon: CalendarDays},
  {id: 'courses', href: '#/courses', label: '课程', icon: Library},
  {id: 'pack', href: '#/pack', label: '资料包', icon: Package},
  {id: 'tasks', href: '#/tasks', label: '事项', icon: NotebookPen},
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
  const {state, appInfo} = useApp()
  const [query, setQuery] = useState('')
  const [selected, setSelected] = useState(0)
  const [liveHits, setLiveHits] = useState<SearchHit[]>([])
  const inputRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    const trimmed = query.trim()
    if (!open || !trimmed) {
      setLiveHits([])
      return
    }
    let cancelled = false
    const timer = window.setTimeout(async () => {
      try {
        const res = await api<SearchResponse>(
          `/search?q=${encodeURIComponent(trimmed)}&limit=4&record_history=false`,
        )
        if (!cancelled) setLiveHits(res.hits || [])
      } catch {
        if (!cancelled) setLiveHits([])
      }
    }, 180)
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
  }, [open, query])

  const items = useMemo(() => {
    const trimmed = query.trim()
    const pages = [
      ...[...MAIN_NAV, ...BOTTOM_NAV].map(p => ({
        id: `page:${p.id}`,
        group: '页面',
        label: p.label,
        meta: '',
        href: p.href,
        icon: p.icon,
      })),
      {
        id: 'page:library',
        group: '页面',
        label: '学习空间',
        meta: '',
        href: '#/library',
        icon: FolderOpen,
      },
      ...(appInfo?.can_open_data_dir
        ? [
            {
              id: 'page:ai-connect',
              group: '页面',
              label: '外部 AI 接入（CLI & MCP）',
              meta: 'Claude Code · Codex · Cursor · Claude Desktop',
              href: settingsHref('ai-connect'),
              icon: Plug,
            },
          ]
        : []),
    ]
    const courses = (state?.courses ?? []).map(c => ({
      id: `course:${c.id}`,
      group: '本学期课程',
      label: c.name,
      meta: [c.teachers, c.code].filter(Boolean).join(' · '),
      href: courseHref(c.id),
      icon: BookOpen,
    }))
    const all = [...pages, ...courses]
    const q = trimmed.toLocaleLowerCase()
    if (!q) return all
    const searchAction = {
      id: `search-full:${trimmed}`,
      group: '全学期搜索',
      label: `在全学期原话与摘要中搜索「${trimmed}」`,
      meta: '按回车查看全部匹配与筛选',
      href: searchHref(trimmed),
      icon: Search,
    }
    const hitItems = liveHits.map(hit => ({
      id: `hit:${hit.id}`,
      group: '课堂命中',
      label: hit.text.length > 56 ? `${hit.text.slice(0, 56)}…` : hit.text,
      meta: [
        hit.course_name,
        hit.lesson_title,
        hit.start !== null ? formatClock(hit.start) : '',
      ]
        .filter(Boolean)
        .join(' · '),
      href: courseHref(hit.course_id, hit.lesson_id, hit.start),
      icon: Search,
    }))
    const matchedNav = all.filter(
      item =>
        item.label.toLocaleLowerCase().includes(q) ||
        item.meta.toLocaleLowerCase().includes(q),
    )
    return [searchAction, ...hitItems, ...matchedNav]
  }, [state?.courses, appInfo?.can_open_data_dir, query, liveHits])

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
                placeholder="搜全学期课堂原话、页面或课程…"
                aria-label="搜全学期课堂原话、页面或课程"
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
  const {
    state,
    appUpdate,
    recentCourseIds,
    toasts,
    dismissToast,
    commandOpen,
    setCommandOpen,
    loginOpen,
    setLoginOpen,
    login,
    logout,
  } = useApp()
  const {state: sidebarState, isMobile, setOpenMobile} = useSidebar()
  const hasAppUpdate = Boolean(appUpdate?.update_available && appUpdate.latest_version)
  const [dismissedUpdateVersion, setDismissedUpdateVersion] = useState<string | null>(() => {
    try {
      return localStorage.getItem(UPDATE_DISMISSED_STORAGE_KEY)
    } catch {
      return null
    }
  })
  const [sessionHiddenUpdateVersion, setSessionHiddenUpdateVersion] = useState<string | null>(null)

  const updateSections = useMemo(
    () => extractReleaseSections(appUpdate?.notes, 4),
    [appUpdate?.notes],
  )
  const showUpdateCard = Boolean(
    hasAppUpdate &&
      appUpdate?.latest_version &&
      !(route.page === 'settings' && route.subTab === 'about') &&
      !isUpdateDismissed(dismissedUpdateVersion, appUpdate.latest_version) &&
      !isUpdateDismissed(sessionHiddenUpdateVersion, appUpdate.latest_version),
  )

  function dismissUpdateCard() {
    const version = appUpdate?.latest_version
    if (!version) return
    setDismissedUpdateVersion(version)
    try {
      localStorage.setItem(UPDATE_DISMISSED_STORAGE_KEY, version)
    } catch {
      // Ignore storage write errors in restricted environments.
    }
  }

  function openUpdateFromCard() {
    const version = appUpdate?.latest_version
    if (version) setSessionHiddenUpdateVersion(version)
    setOpenMobile(false)
    onNavigate(settingsHref('about'))
  }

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
                const showUpdateDot = link.id === 'settings' && hasAppUpdate
                const tooltipText = showUpdateDot
                  ? `${link.label} · 新版本 v${appUpdate?.latest_version}`
                  : link.label
                return (
                  <SidebarMenuItem key={link.id}>
                    <SidebarMenuButton
                      isActive={isActive}
                      tooltip={tooltipText}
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
                    {showUpdateDot && (
                      sidebarState === 'collapsed' && !isMobile ? (
                        <span
                          className="wb-update-dot wb-update-dot-collapsed"
                          aria-label={`发现新版本 v${appUpdate?.latest_version}`}
                        />
                      ) : (
                        <SidebarMenuBadge>
                          <span
                            className="wb-update-dot"
                            aria-label={`发现新版本 v${appUpdate?.latest_version}`}
                          />
                        </SidebarMenuBadge>
                      )
                    )}
                  </SidebarMenuItem>
                )
              })}
              <SidebarMenuItem>
                <SidebarMenuButton
                  size="lg"
                  isActive={activeNav === 'library'}
                  tooltip={`${userName} · 学习空间`}
                  render={
                    <a
                      href="#/library"
                      aria-current={activeNav === 'library' ? 'page' : undefined}
                      onClick={() => setOpenMobile(false)}
                    />
                  }
                >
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
            <div className="buaa-navigation wb-trigger-wrap">
              <SidebarTrigger
                aria-label={isMobile ? '打开导航' : sidebarState === 'expanded' ? '收起侧栏' : '展开侧栏'}
                title="切换侧栏（⌘/Ctrl+B）"
              />
              {isMobile && hasAppUpdate && (
                <span className="wb-update-dot" aria-hidden="true" />
              )}
            </div>
            <span className="wb-topbar-sep" aria-hidden="true" />
            <div className="wb-breadcrumb" title={breadcrumb}>
              {breadcrumb}
            </div>
          </div>

          <div className="wb-topbar-right">
            <button
              type="button"
              className="wb-cmd-trigger"
              onClick={() => setCommandOpen(true)}
              aria-label="打开快速跳转"
            >
              <Search size={14} aria-hidden="true" />
              <span>搜索…</span>
              <kbd className="wb-kbd">⌘K</kbd>
            </button>

            {topbarExtra}

            {!topbarExtra && auth && (
              auth.logged_in && auth.recording_authorized === false ? (
                <button
                  type="button"
                  className="wb-btn wb-btn-primary wb-btn-sm"
                  onClick={() => void login()}
                  title={auth.message || '录播授权未完成，点击重新登录'}
                >
                  <LogIn size={14} aria-hidden="true" />
                  <span>重新登录</span>
                </button>
              ) : auth.logged_in ? (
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
                  <span>{auth.state === 'waiting' ? '等待登录…' : '登录'}</span>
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

      <AnimatePresence>
        {showUpdateCard && appUpdate?.latest_version && (
          <motion.aside
            key={appUpdate.latest_version}
            className="wb-update-card"
            role="region"
            aria-label={`发现新版本 v${appUpdate.latest_version}`}
            initial={{opacity: 0, y: 12, scale: 0.98}}
            animate={{opacity: 1, y: 0, scale: 1}}
            exit={{opacity: 0, y: 8, scale: 0.98}}
            transition={{duration: 0.18, ease: [0.22, 1, 0.36, 1]}}
          >
            <div className="wb-update-card-head">
              <div className="wb-update-card-title">
                <span className="wb-update-dot" aria-hidden="true" />
                <span>发现新版本</span>
                <span className="wb-update-card-ver wb-mono-num">v{appUpdate.latest_version}</span>
              </div>
              <button
                type="button"
                className="wb-update-card-close"
                aria-label="关闭更新提示"
                onClick={dismissUpdateCard}
              >
                <X size={14} aria-hidden="true" />
              </button>
            </div>

            {updateSections.length > 0 && (
              <div className="wb-update-card-body">
                {updateSections.map((section, sectionIdx) => (
                  <div key={`${section.heading ?? 'default'}-${sectionIdx}`} className="wb-update-card-section">
                    {section.heading && (
                      <div className="wb-update-card-section-title">{section.heading}</div>
                    )}
                    <ul className="wb-update-card-list">
                      {section.items.map((item, index) => (
                        <li key={`${index}-${item}`}>{item}</li>
                      ))}
                    </ul>
                  </div>
                ))}
              </div>
            )}

            <div className="wb-update-card-actions">
              <button
                type="button"
                className="wb-btn wb-btn-primary wb-btn-sm"
                onClick={openUpdateFromCard}
              >
                <Download size={13} aria-hidden="true" />
                <span>立即更新</span>
              </button>
              <button
                type="button"
                className="wb-setting-ghost-btn"
                onClick={dismissUpdateCard}
              >
                稍后
              </button>
            </div>
          </motion.aside>
        )}
      </AnimatePresence>

      <CommandPalette open={commandOpen} onClose={() => setCommandOpen(false)} onNavigate={onNavigate} />
      <LoginModal open={loginOpen} onClose={() => setLoginOpen(false)} />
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
