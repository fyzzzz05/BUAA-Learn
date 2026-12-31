import {createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode} from 'react'
import {api} from './api'
import {visibleTasks} from '@/shared/lib/findings'
import {isActive, sameJobs} from './jobPolling'
import type {AppInfo, AppStatePayload, AppUpdate, JobItem} from './types'
import {readStorage, writeStorage} from '@/shared/lib/format'
import {
  UPDATE_BACKGROUND_CHECK_INTERVAL_MS,
  UPDATE_CHECK_STORAGE_KEY,
  readCachedUpdate,
  shouldRunSilentUpdateCheck,
  type CachedUpdateCheck,
} from '@/features/settings/updateCheck'

export interface ToastMessage {
  id: number
  text: string
  tone: 'default' | 'success' | 'danger'
}

interface AppContextValue {
  state: AppStatePayload | null
  appInfo: AppInfo | null
  appUpdate: AppUpdate | null
  checkAppUpdate: () => Promise<AppUpdate>
  loading: boolean
  error: string
  recentCourseIds: string[]
  toasts: ToastMessage[]
  commandOpen: boolean
  setCommandOpen: (open: boolean) => void
  loginOpen: boolean
  setLoginOpen: (open: boolean) => void
  offlineMode: boolean
  enterOfflineMode: () => void
  refresh: () => Promise<AppStatePayload | null>
  notify: (text: string, tone?: ToastMessage['tone']) => void
  dismissToast: (id: number) => void
  rememberCourse: (courseId: string) => void
  login: () => Promise<void>
  loginWithWebView: () => Promise<void>
  logout: () => Promise<void>
  enqueueAction: (
    path: string,
    successMessage?: string,
    options?: {silent?: boolean; onError?: (message: string) => void},
  ) => Promise<JobItem | null>
  toggleTask: (taskId: string, done: boolean) => Promise<void>
}

const AppContext = createContext<AppContextValue | null>(null)

export function AppProvider({children}: {children: ReactNode}) {
  const [state, setState] = useState<AppStatePayload | null>(null)
  const [appInfo, setAppInfo] = useState<AppInfo | null>(null)
  const [appUpdate, setAppUpdate] = useState<AppUpdate | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')
  const [recentCourseIds, setRecentCourseIds] = useState<string[]>(() =>
    readStorage<string[]>('buaa-recent-courses', []),
  )
  const [toasts, setToasts] = useState<ToastMessage[]>([])
  const [commandOpen, setCommandOpen] = useState(false)
  const [loginOpen, setLoginOpen] = useState(false)
  const [offlineMode, setOfflineMode] = useState(false)
  const toastSeq = useRef(0)
  const prevActiveIds = useRef<Set<string>>(new Set())
  const watchedJobIdsRef = useRef<Set<string>>(new Set())

  const dismissToast = useCallback((id: number) => {
    setToasts(list => list.filter(t => t.id !== id))
  }, [])

  const notify = useCallback((text: string, tone: ToastMessage['tone'] = 'default') => {
    const id = ++toastSeq.current
    setToasts(list => [...list.slice(-2), {id, text, tone}])
    window.setTimeout(() => {
      setToasts(list => list.filter(t => t.id !== id))
    }, 3600)
  }, [])

  const refresh = useCallback(async () => {
    try {
      const next = await api<AppStatePayload>('/state')
      next.tasks = visibleTasks(next.tasks)
      // Detect newly finished jobs for gentle feedback
      const running = new Set(
        next.jobs.filter(isActive).map(j => j.id),
      )
      for (const prevId of prevActiveIds.current) {
        if (!running.has(prevId)) {
          if (!watchedJobIdsRef.current.delete(prevId)) {
            continue
          }
          const doneJob = next.jobs.find(j => j.id === prevId)
          if (doneJob?.status === 'completed') {
            notify(doneJob.message || '后台任务已完成', 'success')
          } else if (doneJob?.status === 'failed') {
            notify(doneJob.message || '后台任务未完成', 'danger')
          }
        }
      }
      prevActiveIds.current = running
      for (const id of watchedJobIdsRef.current) {
        if (!running.has(id)) watchedJobIdsRef.current.delete(id)
      }
      setState(next)
      setError('')
      setLoading(false)
      return next
    } catch (err) {
      const message = err instanceof Error ? err.message : '无法连接本地学习服务'
      setError(message)
      setLoading(false)
      return null
    }
  }, [notify])

  const checkAppUpdate = useCallback(async () => {
    const res = await api<AppUpdate>('/app/check-update', {method: 'POST'})
    setAppUpdate(res)
    const entry: CachedUpdateCheck = {
      checkedAt: Date.now(),
      currentVersion: res.current_version,
      result: res,
    }
    writeStorage(UPDATE_CHECK_STORAGE_KEY, entry)
    return res
  }, [])

  useEffect(() => {
    void refresh()
  }, [refresh])

  // Automatic startup update check (5m cooldown per launch) + hourly background check.
  useEffect(() => {
    let active = true
    let timer: number | undefined
    let interval: number | undefined
    void api<AppInfo>('/app/info')
      .then(info => {
        if (!active || info?.runtime !== 'tauri') return
        setAppInfo(info)
        const cached = readStorage<unknown>(UPDATE_CHECK_STORAGE_KEY, null)
        const cachedResult = readCachedUpdate(cached, info.version)
        if (cachedResult) setAppUpdate(cachedResult)
        if (shouldRunSilentUpdateCheck(cached, info.version)) {
          timer = window.setTimeout(() => {
            if (!active) return
            void checkAppUpdate().catch(() => undefined)
          }, 1200)
        }
        interval = window.setInterval(() => {
          if (!active) return
          const latestCache = readStorage<unknown>(UPDATE_CHECK_STORAGE_KEY, null)
          if (shouldRunSilentUpdateCheck(latestCache, info.version)) {
            void checkAppUpdate().catch(() => undefined)
          }
        }, UPDATE_BACKGROUND_CHECK_INTERVAL_MS)
      })
      .catch(() => undefined)
    return () => {
      active = false
      if (timer !== undefined) window.clearTimeout(timer)
      if (interval !== undefined) window.clearInterval(interval)
    }
  }, [checkAppUpdate])

  const owner = state?.auth.profile?.owner
  const jobs = state?.jobs
  const waiting = state?.auth.state === 'waiting'

  useEffect(() => {
    if (!waiting && !jobs?.some(isActive)) return
    const controller = new AbortController()
    let timer: number
    const poll = async () => {
      if (owner && jobs && !waiting) {
        try {
          const next = await api<{owner: string; jobs: JobItem[]}>('/jobs', {signal: controller.signal})
          if (controller.signal.aborted) return
          if (next.owner === owner && sameJobs(jobs, next.jobs)) {
            setState(prev => prev?.jobs === jobs && prev.auth.profile?.owner === owner
              ? {...prev, jobs: next.jobs} : prev)
            return
          }
        } catch {
          if (!controller.signal.aborted) timer = window.setTimeout(poll, 1800)
          return
        }
      }
      // Refresh the workspace when authentication or job results change.
      if (!await refresh() && !controller.signal.aborted) timer = window.setTimeout(poll, 1800)
    }
    timer = window.setTimeout(poll, 1800)
    return () => {
      controller.abort()
      window.clearTimeout(timer)
    }
  }, [owner, waiting, jobs, refresh])

  // Global Cmd/Ctrl+K shortcut
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        setCommandOpen(open => !open)
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [])

  const rememberCourse = useCallback((courseId: string) => {
    setRecentCourseIds(prev => {
      const next = [courseId, ...prev.filter(id => id !== courseId)].slice(0, 5)
      writeStorage('buaa-recent-courses', next)
      return next
    })
  }, [])

  useEffect(() => {
    if (state?.auth.logged_in) {
      setLoginOpen(false)
      setOfflineMode(false)
    }
  }, [state?.auth.logged_in])

  const enterOfflineMode = useCallback(() => {
    setOfflineMode(true)
  }, [])

  const login = useCallback(async () => {
    setLoginOpen(true)
  }, [])

  const loginWithWebView = useCallback(async () => {
    try {
      await api('/auth/login', {method: 'POST'})
      setLoginOpen(false)
      notify('请在新打开的登录窗口中完成北航 SSO 登录')
      await refresh()
    } catch (err) {
      notify(err instanceof Error ? err.message : '无法发起登录', 'danger')
    }
  }, [notify, refresh])

  const logout = useCallback(async () => {
    try {
      await api('/auth/logout', {method: 'POST'})
      setOfflineMode(false)
      setLoginOpen(false)
      notify('已断开学校连接')
      await refresh()
    } catch (err) {
      notify(err instanceof Error ? err.message : '退出失败', 'danger')
    }
  }, [notify, refresh])

  const enqueueAction = useCallback(async (
    path: string,
    successMessage?: string,
    options?: {silent?: boolean; onError?: (message: string) => void},
  ) => {
    try {
      const job = await api<JobItem>(path, {method: 'POST'})
      if (!options?.silent && job?.id) {
        watchedJobIdsRef.current.add(job.id)
      }
      if (!options?.silent && successMessage) notify(successMessage)
      await refresh()
      return job
    } catch (err) {
      const message = err instanceof Error ? err.message : '操作失败'
      options?.onError?.(message)
      if (!options?.silent) {
        notify(message, 'danger')
      }
      return null
    }
  }, [notify, refresh])

  const toggleTask = useCallback(async (taskId: string, done: boolean) => {
    setState(prev =>
      prev ? {...prev, tasks: prev.tasks.map(t => (t.id === taskId ? {...t, done} : t))} : prev,
    )
    try {
      await api(`/tasks/${encodeURIComponent(taskId)}`, {
        method: 'PATCH',
        body: JSON.stringify({done}),
      })
    } catch (err) {
      // Roll back on failure
      setState(prev =>
        prev ? {...prev, tasks: prev.tasks.map(t => (t.id === taskId ? {...t, done: !done} : t))} : prev,
      )
      notify(err instanceof Error ? err.message : '更新待办状态失败', 'danger')
    }
  }, [notify])

  const value = useMemo<AppContextValue>(
    () => ({
      state,
      appInfo,
      appUpdate,
      checkAppUpdate,
      loading,
      error,
      recentCourseIds,
      toasts,
      commandOpen,
      setCommandOpen,
      loginOpen,
      setLoginOpen,
      offlineMode,
      enterOfflineMode,
      refresh,
      notify,
      dismissToast,
      rememberCourse,
      login,
      loginWithWebView,
      logout,
      enqueueAction,
      toggleTask,
    }),
    [
      state,
      appInfo,
      appUpdate,
      checkAppUpdate,
      loading,
      error,
      recentCourseIds,
      toasts,
      commandOpen,
      loginOpen,
      offlineMode,
      enterOfflineMode,
      refresh,
      notify,
      dismissToast,
      rememberCourse,
      login,
      loginWithWebView,
      logout,
      enqueueAction,
      toggleTask,
    ],
  )

  return <AppContext.Provider value={value}>{children}</AppContext.Provider>
}

export function useApp() {
  const ctx = useContext(AppContext)
  if (!ctx) throw new Error('useApp must be used inside AppProvider')
  return ctx
}
