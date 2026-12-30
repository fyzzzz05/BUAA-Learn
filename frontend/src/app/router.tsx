import {useCallback, useEffect, useState} from 'react'

export type RoutePage =
  | 'today'
  | 'timetable'
  | 'search'
  | 'assistant'
  | 'courses'
  | 'course'
  | 'library'
  | 'pack'
  | 'tasks'
  | 'automations'
  | 'jobs'
  | 'settings'

export interface ParsedRoute {
  page: RoutePage
  courseId?: string
  lessonId?: string
  scope?: string
  subTab?: string
  query?: string
  replayRange?: {start: number; end: number} | null
  seekTime?: number | null
}

function safeDecode(value: string): string {
  try {
    return decodeURIComponent(value)
  } catch {
    return value
  }
}

export function parseHash(hash: string): ParsedRoute {
  const cleaned = (hash || '#/timetable').replace(/^#\/?/, '')
  const [pathPart, queryPart = ''] = cleaned.split('?')
  const segments = pathPart.split('/').filter(Boolean).map(safeDecode)
  const params = new URLSearchParams(queryPart)

  const head = segments[0] || 'today'
  if (head === 'today') return {page: 'today'}
  if (head === 'timetable') return {page: 'timetable'}
  if (head === 'search') return {page: 'search', query: params.get('q') || undefined}
  if (head === 'courses') return {page: 'courses'}
  if (head === 'library') return {page: 'library'}
  if (head === 'pack') return {page: 'pack', courseId: segments[1] || undefined}
  if (head === 'tasks') return {page: 'tasks'}
  if (head === 'automations') return {page: 'automations'}
  if (head === 'settings') {
    const rawTab = segments[1] || params.get('tab') || undefined
    const validTabs = new Set(['model', 'general', 'ai-connect', 'about'])
    return {
      page: 'settings',
      subTab: rawTab && validTabs.has(rawTab) ? rawTab : undefined,
    }
  }
  if (head === 'jobs') return {page: 'jobs', subTab: segments[1] === 'assistant' ? 'assistant' : 'tasks'}

  if (head === 'course' && segments[1]) {
    const lessonIdx = segments.indexOf('lesson')
    const rawTime = params.get('t')
    const parsedTime = rawTime !== null && rawTime !== '' ? Number(rawTime) : NaN
    const seekTime = Number.isFinite(parsedTime) && parsedTime >= 0 ? parsedTime : null
    return {
      page: 'course',
      courseId: segments[1],
      lessonId: lessonIdx >= 0 ? segments[lessonIdx + 1] : undefined,
      seekTime,
    }
  }

  if (head === 'assistant') {
    const start = Number(params.get('start'))
    const end = Number(params.get('end'))
    const replayRange = Number.isFinite(start) && Number.isFinite(end) && end > start
      ? {start, end}
      : null
    return {
      page: 'assistant',
      scope: segments[1] || params.get('scope') || undefined,
      lessonId: params.get('lesson') || undefined,
      replayRange,
    }
  }

  return {page: 'timetable'}
}

export function courseHref(courseId: string, lessonId?: string, seekTime?: number | null): string {
  const base = `#/course/${encodeURIComponent(courseId)}`
  if (!lessonId) return base
  const path = `${base}/lesson/${encodeURIComponent(lessonId)}`
  if (seekTime !== undefined && seekTime !== null && Number.isFinite(seekTime) && seekTime >= 0) {
    return `${path}?t=${Math.floor(seekTime)}`
  }
  return path
}

export function packHref(courseId?: string): string {
  return courseId ? `#/pack/${encodeURIComponent(courseId)}` : '#/pack'
}

export function searchHref(query?: string): string {
  const q = (query || '').trim()
  return q ? `#/search?q=${encodeURIComponent(q)}` : '#/search'
}

export function settingsHref(tab?: 'model' | 'general' | 'ai-connect' | 'about'): string {
  return tab ? `#/settings?tab=${encodeURIComponent(tab)}` : '#/settings'
}

export function assistantHref(scope?: string, lessonId?: string, range?: {start: number; end: number} | null): string {
  const base = scope ? `#/assistant/${encodeURIComponent(scope)}` : '#/assistant'
  const params = new URLSearchParams()
  if (lessonId) params.set('lesson', lessonId)
  if (range) {
    params.set('start', String(Math.floor(range.start)))
    params.set('end', String(Math.floor(range.end)))
  }
  const query = params.toString()
  return query ? `${base}?${query}` : base
}

export function replaceHash(href: string) {
  if (window.location.hash !== href) {
    window.history.replaceState(null, '', href)
    window.dispatchEvent(new Event('hashchange'))
  }
}

export function useRoute() {
  const [route, setRoute] = useState<ParsedRoute>(() => parseHash(window.location.hash))

  useEffect(() => {
    const onHashChange = () => setRoute(parseHash(window.location.hash))
    window.addEventListener('hashchange', onHashChange)
    return () => window.removeEventListener('hashchange', onHashChange)
  }, [])

  const navigate = useCallback((href: string) => {
    if (window.location.hash === href) {
      setRoute(parseHash(href))
    } else {
      window.location.hash = href
    }
  }, [])

  return {route, navigate}
}
