import type {LessonSummary, TimetableData} from '@/app/types'
import {localClock} from '../timetable/model'

export function lessonWeek(date: string | undefined, term?: TimetableData): number | null {
  if (!date || !term?.start || !term.weeks) return null
  const parsed = new Date(date)
  if (!Number.isFinite(parsed.getTime())) return null
  const day = localClock(parsed).date
  const week = Math.floor((Date.parse(day) - Date.parse(term.start)) / 604_800_000) + 1
  return week >= 1 && week <= term.weeks ? week : null
}

export function needsCatalogueRefresh(
  lessons: LessonSummary[], syncedAt?: string | null, now = Date.now(),
) {
  const age = now - Date.parse(syncedAt || '')
  return !lessons.length || !Number.isFinite(age) || age < 0 || age >= 5 * 60_000
}
