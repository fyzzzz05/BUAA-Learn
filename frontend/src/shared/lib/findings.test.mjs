import test from 'node:test'
import assert from 'node:assert/strict'
import {visibleTasks, visibleNotices} from './findings.ts'

const source = {course_id: 'english', lesson_id: '1'}
test('a confirmed task keeps its completion state when a note repeats the same assignment', () => {
  const task = {...source, start: 0, source_kind: 'homework', source_clue_id: 'x', done: true,
    text: '完成练习', source_quote: '下周交作业，完成英语阅读练习。'}
  const draft = {...source, source_starts: [0], text: '完成英语阅读练习'}
  const others = [{...draft, lesson_id: '2'}, {...draft, source_starts: [2]}, {...draft, text: '阅读练习'}]
  assert.deepEqual(visibleTasks([draft, task, ...others]), [task, ...others])
})

test('a notice and confirmed quote are merged only for the same lesson and cue', () => {
  const clue = {...source, kind: 'exam', start: 10, quote: '注意，下周三期末考试，带好学生证。'}
  const notice = {...source, text: '下周三期末考试', source_starts: [10]}
  const others = [{...notice, course_id: 'math'}, {...notice, source_starts: [20]}]
  assert.deepEqual(visibleNotices([notice, ...others], [clue]), others)
})
