import test from 'node:test'
import assert from 'node:assert/strict'
import {
  completedCourseJobKey,
  needsOverviewReconcile,
  resolvePackAvailability,
} from './packState.ts'

test('resolvePackAvailability uses batch availability when overview snapshot is stale', () => {
  const overview = {
    course_id: 'c1',
    summary: {total_lessons: 7, available_lessons: 0, new_lessons: 0, updated_lessons: 0, unchanged_lessons: 7, missing_items: []},
  }
  const batch = {course_id: 'c1', completed: 4, partial: 2, total: 7}
  assert.deepEqual(resolvePackAvailability(overview, batch), {
    batchAvailable: 6,
    availableLessons: 6,
    totalLessons: 7,
  })
})

test('resolvePackAvailability ignores mismatched course batch state', () => {
  const overview = {
    course_id: 'c1',
    summary: {total_lessons: 3, available_lessons: 1, new_lessons: 0, updated_lessons: 0, unchanged_lessons: 3, missing_items: []},
  }
  const batch = {course_id: 'c2', completed: 5, partial: 1, total: 6}
  assert.deepEqual(resolvePackAvailability(overview, batch), {
    batchAvailable: 0,
    availableLessons: 1,
    totalLessons: 3,
  })
})

test('needsOverviewReconcile flags when batch reports more ready lessons or more total lessons than overview', () => {
  const staleOverview = {
    course_id: 'c1',
    summary: {total_lessons: 7, available_lessons: 0, new_lessons: 0, updated_lessons: 0, unchanged_lessons: 7, missing_items: []},
    lessons: Array.from({length: 7}, (_, i) => ({lesson_id: `l${i}`})),
  }
  const freshBatch = {
    course_id: 'c1',
    completed: 4,
    partial: 2,
    lessons: Array.from({length: 7}, (_, i) => ({lesson_id: `l${i}`})),
  }
  assert.equal(needsOverviewReconcile(staleOverview, freshBatch, 'c1'), 'c1:6:7')
  assert.equal(needsOverviewReconcile(staleOverview, freshBatch, 'c2'), null)

  const syncedOverview = {
    ...staleOverview,
    summary: {...staleOverview.summary, available_lessons: 6},
  }
  assert.equal(needsOverviewReconcile(syncedOverview, freshBatch, 'c1'), null)

  const moreLessonsBatch = {
    ...freshBatch,
    lessons: Array.from({length: 8}, (_, i) => ({lesson_id: `l${i}`})),
  }
  assert.equal(needsOverviewReconcile(syncedOverview, moreLessonsBatch, 'c1'), 'c1:6:8')
})

test('completedCourseJobKey tracks completed batch-fetch and course-sync jobs for the selected course only', () => {
  const jobs = [
    {id: 'j1', kind: 'batch-fetch', target: 'c1', status: 'completed', updated_at: '2026-12-22T01:00:00Z'},
    {id: 'j2', kind: 'batch-fetch', target: 'c1', status: 'running', updated_at: '2026-12-22T02:00:00Z'},
    {id: 'j3', kind: 'course-sync', target: 'c2', status: 'completed', updated_at: '2026-12-22T03:00:00Z'},
    {id: 'j4', kind: 'course-sync', target: 'c1', status: 'completed', updated_at: '2026-12-22T04:00:00Z'},
  ]
  assert.equal(
    completedCourseJobKey(jobs, 'c1'),
    'j1:2026-12-22T01:00:00Z|j4:2026-12-22T04:00:00Z',
  )
  assert.equal(completedCourseJobKey(jobs, 'c2'), 'j3:2026-12-22T03:00:00Z')
})
