import test from 'node:test'
import assert from 'node:assert/strict'
import {buildSync} from 'esbuild'

const {outputFiles: [bundle]} = buildSync({
  entryPoints: [new URL('./findings.ts', import.meta.url).pathname],
  bundle: true, write: false, format: 'esm', target: 'es2022',
})
const {lessonFindings} = await import(
  `data:text/javascript;base64,${Buffer.from(bundle.text).toString('base64')}`
)

const homework = {lesson_id: 'a', kind: 'homework', start: 0, end: 4, quote: '下周交作业', status: 'pending'}
const lesson = {
  lesson: {id: 'a'},
  materials: {segments: [{id: 's0', start: 0, end: 4}, {id: 's1', start: 4, end: 8}]},
}

test('subtitle-only lessons show pending and confirmed clues with the right source', () => {
  const {assignments, notices} = lessonFindings({...lesson, clues: [
    homework, {...homework, lesson_id: 'b'}, {...homework, status: 'ignored'},
    {...homework, kind: 'exam', title: '期末闭卷', start: 4, end: 8, status: 'confirmed'},
    {...homework, kind: 'schedule', quote: '下周停课', start: 4, end: 8},
  ]})
  assert.equal(assignments.length, 1)
  assert.equal(assignments[0].pending, true)
  assert.deepEqual(assignments[0].evidence_ids, ['s0'])
  assert.deepEqual(notices.map(x => x.text), ['期末闭卷', '下周停课'])
  assert.equal(notices[0].pending, false)
  assert.deepEqual(notices[0].evidence_ids, ['s1'])
})

test('saved findings survive without subtitles and the same source is not repeated', () => {
  const saved = {text: '交练习题', evidence_ids: ['s0'], deadline: '下周'}
  for (const analysis of [{assignments: [saved]}, {sections: [{assignments: [saved]}]}]) {
    assert.deepEqual(lessonFindings({analysis}).assignments, [saved])
    assert.deepEqual(lessonFindings({...lesson, analysis, clues: [homework]}).assignments, [saved])
  }
})

test('legacy notice links to its quote without repeating it', () => {
  const saved = {text: '下周三期末考试'}
  const clue = {...homework, kind: 'exam', quote: '注意，下周三期末考试，带好学生证。'}
  const result = lessonFindings({...lesson, analysis: {notices: [saved]}, clues: [clue]})
  assert.deepEqual(result.notices, [{...saved, start: 0, evidence_ids: ['s0']}])
  assert.equal(saved.start, undefined)
})
