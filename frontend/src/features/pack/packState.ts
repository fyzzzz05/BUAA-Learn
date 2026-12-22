import type {BatchFetchState, CoursePackOverview, JobItem} from '../../app/types'

export function countBatchAvailableLessons(batch: Pick<BatchFetchState, 'completed' | 'partial'> | null | undefined): number {
  if (!batch) return 0
  return (batch.completed ?? 0) + (batch.partial ?? 0)
}

export function resolvePackAvailability(
  overview: Pick<CoursePackOverview, 'course_id' | 'summary'> | null | undefined,
  batch: Pick<BatchFetchState, 'course_id' | 'completed' | 'partial' | 'total'> | null | undefined,
): {batchAvailable: number; availableLessons: number; totalLessons: number} {
  const alignedBatch = !overview || !batch || overview.course_id === batch.course_id ? batch : null
  const batchAvailable = countBatchAvailableLessons(alignedBatch)
  const availableLessons = Math.max(overview?.summary.available_lessons ?? 0, batchAvailable)
  const totalLessons = Math.max(overview?.summary.total_lessons ?? 0, alignedBatch?.total ?? 0)
  return {batchAvailable, availableLessons, totalLessons}
}

export function needsOverviewReconcile(
  overview: Pick<CoursePackOverview, 'course_id' | 'summary' | 'lessons'> | null | undefined,
  batch: Pick<BatchFetchState, 'course_id' | 'completed' | 'partial' | 'lessons'> | null | undefined,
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
