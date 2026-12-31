import type {BatchFetchLesson, BatchFetchState, CoursePackOverview, CoursePackRunState, JobItem} from '../../app/types'

export interface CourseScopedRunState {
  courseId: string
  state: CoursePackRunState
}

export function selectCourseRunState(
  entry: CourseScopedRunState | null | undefined,
  selectedCourseId: string,
): CoursePackRunState | null {
  if (!entry || !selectedCourseId || entry.courseId !== selectedCourseId) return null
  return entry.state
}

export function hasExportableBatchMaterial(
  lesson: Pick<BatchFetchLesson, 'has_transcript' | 'has_slides' | 'has_summary' | 'has_chapters'>,
): boolean {
  return Boolean(lesson.has_transcript || lesson.has_slides || lesson.has_summary || lesson.has_chapters)
}

export function countBatchAvailableLessons(
  batch: Pick<BatchFetchState, 'completed'> & {
    lessons?: ReadonlyArray<Pick<BatchFetchLesson, 'has_transcript' | 'has_slides' | 'has_summary' | 'has_chapters'>>
  } | null | undefined,
): number {
  if (!batch) return 0
  if (Array.isArray(batch.lessons)) {
    return batch.lessons.filter(hasExportableBatchMaterial).length
  }
  return batch.completed ?? 0
}

export function resolvePackAvailability(
  overview: Pick<CoursePackOverview, 'course_id' | 'summary'> | null | undefined,
  batch: (Pick<BatchFetchState, 'course_id' | 'completed' | 'total'> & {
    lessons?: ReadonlyArray<Pick<BatchFetchLesson, 'has_transcript' | 'has_slides' | 'has_summary' | 'has_chapters'>>
  }) | null | undefined,
): {batchAvailable: number; availableLessons: number; totalLessons: number} {
  const alignedBatch = !overview || !batch || overview.course_id === batch.course_id ? batch : null
  const batchAvailable = countBatchAvailableLessons(alignedBatch)
  const availableLessons = Math.max(overview?.summary.available_lessons ?? 0, batchAvailable)
  const totalLessons = Math.max(overview?.summary.total_lessons ?? 0, alignedBatch?.total ?? 0)
  return {batchAvailable, availableLessons, totalLessons}
}

export function needsOverviewReconcile(
  overview: Pick<CoursePackOverview, 'course_id' | 'summary' | 'lessons'> | null | undefined,
  batch: (Pick<BatchFetchState, 'course_id' | 'completed'> & {
    lessons: ReadonlyArray<Pick<BatchFetchLesson, 'has_transcript' | 'has_slides' | 'has_summary' | 'has_chapters'>>
  }) | null | undefined,
  selectedCourseId: string,
): string | null {
  if (!selectedCourseId || !overview || !batch) return null
  if (overview.course_id !== selectedCourseId || batch.course_id !== selectedCourseId) return null
  const batchAvailable = countBatchAvailableLessons(batch)
  const batchLessonCount = batch.lessons.length
  const overviewAvailable = overview.summary?.available_lessons ?? 0
  if (batchAvailable <= overviewAvailable && batchLessonCount <= overview.lessons.length) {
    return null
  }
  return `${selectedCourseId}:${batchAvailable}:${batchLessonCount}`
}

export function completedCourseJobKey(
  jobs: ReadonlyArray<Pick<JobItem, 'id' | 'kind' | 'target' | 'status' | 'updated_at'>> | undefined,
  selectedCourseId: string,
): string {
  if (!selectedCourseId || !jobs) return ''
  return jobs
    .filter(
      j =>
        j.status === 'completed' &&
        (j.kind === 'batch-fetch' || j.kind === 'course-sync') &&
        j.target === selectedCourseId,
    )
    .map(j => `${j.id}:${j.updated_at ?? ''}`)
    .sort()
    .join('|')
}

export function needsPackFetch(batch: BatchFetchState | null | undefined, total: number, available: number): boolean {
  if (!batch) return total === 0 || available === 0
  return batch.total === 0 || batch.pending > 0 || batch.failed > 0 ||
    batch.lessons.some(item => item.status !== 'no_recording' && !hasExportableBatchMaterial(item))
}
