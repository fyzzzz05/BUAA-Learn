import test from 'node:test'
import assert from 'node:assert/strict'
import {
  completedCourseJobKey,
  needsOverviewReconcile,
  resolvePackAvailability,
  needsPackFetch,
  selectCourseRunState,
} from './packState.ts'

const readyLesson = {has_transcript: true, has_slides: true, has_summary: true, has_chapters: true}
const partialWithSlides = {has_transcript: false, has_slides: true, has_summary: false, has_chapters: false}
const emptyPartialLesson = {has_transcript: false, has_slides: false, has_summary: false, has_chapters: false}

test('resolvePackAvailability uses batch lessons with actual materials and excludes empty partials', () => {
  const overview = {
    course_id: 'c1',
    summary: {total_lessons: 7, available_lessons: 0, new_lessons: 0, updated_lessons: 0, unchanged_lessons: 7, missing_items: []},
  }
  const batch = {
    course_id: 'c1',
    completed: 4,
    partial: 3,
    total: 7,
    lessons: [
      readyLesson,
      readyLesson,
      readyLesson,
      readyLesson,
      partialWithSlides,
      emptyPartialLesson,
      emptyPartialLesson,
    ],
  }
  assert.deepEqual(resolvePackAvailability(overview, batch), {
    batchAvailable: 5,
    availableLessons: 5,
    totalLessons: 7,
  })

  // All partial lessons empty -> available stays 0 so export is not enabled prematurely.
  const emptyBatch = {
    course_id: 'c1',
    completed: 0,
    partial: 2,
    total: 2,
    lessons: [emptyPartialLesson, emptyPartialLesson],
  }
  assert.deepEqual(resolvePackAvailability(overview, emptyBatch), {
    batchAvailable: 0,
    availableLessons: 0,
    totalLessons: 7,
  })
})

test('resolvePackAvailability ignores mismatched course batch state', () => {
  const overview = {
    course_id: 'c1',
    summary: {total_lessons: 3, available_lessons: 1, new_lessons: 0, updated_lessons: 0, unchanged_lessons: 3, missing_items: []},
  }
  const batch = {
    course_id: 'c2',
    completed: 5,
    partial: 1,
    total: 6,
    lessons: Array.from({length: 6}, () => readyLesson),
  }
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
    lessons: [
      readyLesson,
      readyLesson,
      readyLesson,
      readyLesson,
      partialWithSlides,
      partialWithSlides,
      emptyPartialLesson,
    ],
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
    lessons: [...freshBatch.lessons, emptyPartialLesson],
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

test('selectCourseRunState ignores stale run state from a previously selected course', () => {
  const completedC1 = {
    courseId: 'c1',
    state: {run_id: 'r1', status: 'completed', stage: 'done', label: '', done: 1, total: 1, percent: 100},
  }
  assert.equal(selectCourseRunState(completedC1, 'c1')?.run_id, 'r1')
  assert.equal(selectCourseRunState(completedC1, 'c2'), null)
  assert.equal(selectCourseRunState(null, 'c1'), null)
})

test('retry empty or video-only legacy partials, skip genuine partials and unavailable recordings', () => {
  const batch = {total: 1, pending: 0, failed: 0}
  const needs = lesson => needsPackFetch({...batch, lessons: [lesson]}, 1, 0)
  assert.equal(needs({...emptyPartialLesson, status: 'partial'}), true)
  assert.equal(needs({...emptyPartialLesson, status: 'partial', has_video: true}), true)
  assert.equal(needs({...emptyPartialLesson, status: 'no_recording'}), false)
  assert.equal(needs({...partialWithSlides, status: 'partial'}), false)
  assert.equal(needsPackFetch(null, 16, 0), true)
})
