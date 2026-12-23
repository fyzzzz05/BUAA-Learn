import test from 'node:test'
import assert from 'node:assert/strict'
import {buildSync} from 'esbuild'

const {outputFiles: [bundle]} = buildSync({
  entryPoints: [new URL('./findings.ts', import.meta.url).pathname],
  bundle: true,
  write: false,
  format: 'esm',
  target: 'es2022',
})
const {lessonFindings} = await import(
  `data:text/javascript;base64,${Buffer.from(bundle.text).toString('base64')}`
)

const baseDetail = {
  lesson: {id: 'l1', course_id: 'c1', course_name: '高数', title: '第一讲', date: '2026-12-01'},
  materials: {
    segments: [{id: 's1', start: 10, end: 15, text: '下周交习题'}],
  },
  analysis: null,
  slides_pdf: null,
  clues: [
    {
      id: 'c-unrefined',
      course_id: 'c1',
      course_name: '高数',
      lesson_id: 'l1',
      lesson_title: '第一讲',
      lesson_date: '2026-12-01',
      kind: 'homework',
      kind_label: '作业',
      title: '完成习题',
      refined: false,
      quote: '下周交习题',
      context_before: '',
      context_after: '',
      start: 10,
      end: 15,
      due_hint: null,
      date_ambiguous: false,
      mention_count: 1,
      occurrences: [],
      status: 'pending',
      bookmarked: false,
      task_id: null,
      has_recording: true,
    },
    {
      id: 'c-confirmed',
      course_id: 'c1',
      course_name: '高数',
      lesson_id: 'l1',
      lesson_title: '第一讲',
      lesson_date: '2026-12-01',
      kind: 'exam',
      kind_label: '考试',
      title: '期中考试',
      refined: false,
      quote: '下周五期中考试',
      context_before: '',
      context_after: '',
      start: 10,
      end: 15,
      due_hint: null,
      date_ambiguous: false,
      mention_count: 1,
      occurrences: [],
      status: 'confirmed',
      bookmarked: false,
      task_id: null,
      has_recording: true,
    },
  ],
}

test('hides unrefined pending clues when model is not configured while preserving confirmed items', () => {
  const hidden = lessonFindings(baseDetail, {includeUnrefinedClues: false})
  assert.equal(hidden.assignments.length, 0)
  assert.equal(hidden.notices.length, 1)
  assert.equal(hidden.notices[0].text, '期中考试')

  const shown = lessonFindings(baseDetail)
  assert.equal(shown.assignments.length, 1)
  assert.equal(shown.assignments[0].text, '完成习题')
})
