import test from 'node:test'
import assert from 'node:assert/strict'
import {fileURLToPath} from 'node:url'
import {buildSync} from 'esbuild'

const {outputFiles: [bundle]} = buildSync({
  entryPoints: [fileURLToPath(new URL('./briefState.ts', import.meta.url))],
  bundle: true, write: false, format: 'esm', target: 'es2022',
})
const {extractPlatformBrief, resolveBriefViewState, reconcileTrackedMaterialJobs} = await import(
  `data:text/javascript;base64,${Buffer.from(bundle.text).toString('base64')}`
)

test('extractPlatformBrief recognizes key_points-only and qa_pairs-only summaries', () => {
  const onlyKeyPoints = extractPlatformBrief({
    platform_summary: {key_points: ['  重点一：留数定理  ', '   ']},
  })
  assert.equal(onlyKeyPoints.hasBrief, true)
  assert.deepEqual(onlyKeyPoints.keyPoints, ['重点一：留数定理'])

  const onlyQa = extractPlatformBrief({
    platform_summary: {
      qa_pairs: [
        {question: '什么是解析函数？', answer: '在区域内处处可导的复变函数。'},
        {question: '   ', answer: '无效问答'},
      ],
    },
  })
  assert.equal(onlyQa.hasBrief, true)
  assert.deepEqual(onlyQa.qaPairs, [
    {question: '什么是解析函数？', answer: '在区域内处处可导的复变函数。'},
  ])

  const empty = extractPlatformBrief({
    platform_chapters: [],
    platform_summary: {overview: '  ', keywords: [' '], key_points: [], qa_pairs: []},
  })
  assert.equal(empty.hasBrief, false)
})

test('resolveBriefViewState distinguishes loading, error, no_summary, and unfetched states', () => {
  assert.equal(
    resolveBriefViewState({
      hasBrief: true,
      hasMaterials: true,
      busyLesson: false,
      materialError: 'refresh failed',
      hasRecording: true,
      loggedIn: true,
    }),
    'brief',
  )
  assert.equal(
    resolveBriefViewState({
      hasBrief: false,
      hasMaterials: false,
      busyLesson: true,
      materialError: '',
      hasRecording: true,
      loggedIn: true,
    }),
    'loading',
  )
  assert.equal(
    resolveBriefViewState({
      hasBrief: false,
      hasMaterials: false,
      busyLesson: false,
      materialError: '本节暂无课堂材料',
      hasRecording: true,
      loggedIn: true,
    }),
    'no_materials',
  )
  assert.equal(
    resolveBriefViewState({
      hasBrief: false,
      hasMaterials: false,
      busyLesson: false,
      materialError: '获取 PPT 截图失败：学校服务返回错误码 5009',
      hasRecording: true,
      loggedIn: true,
    }),
    'error',
  )
  assert.equal(
    resolveBriefViewState({
      hasBrief: false,
      hasMaterials: true,
      busyLesson: false,
      materialError: '',
      hasRecording: true,
      loggedIn: true,
    }),
    'no_summary',
  )
  assert.equal(
    resolveBriefViewState({
      hasBrief: false,
      hasMaterials: false,
      busyLesson: false,
      materialError: '',
      hasRecording: false,
      loggedIn: true,
    }),
    'no_recording',
  )
  assert.equal(
    resolveBriefViewState({
      hasBrief: false,
      hasMaterials: false,
      busyLesson: false,
      materialError: '',
      hasRecording: true,
      loggedIn: false,
    }),
    'login_required',
  )
  assert.equal(
    resolveBriefViewState({
      hasBrief: false,
      hasMaterials: false,
      busyLesson: false,
      materialError: '',
      hasRecording: true,
      loggedIn: true,
    }),
    'unfetched',
  )
})

test('reconcileTrackedMaterialJobs preserves and settles per-lesson failures across lesson switches', () => {
  const initialTracked = {lessonA: 'job-a', lessonC: 'job-c'}
  const initialErrors = {}

  // While job-a is still queued/running, tracking stays intact (even if user is viewing cached lessonB).
  const running = reconcileTrackedMaterialJobs(initialTracked, initialErrors, [
    {id: 'job-a', kind: 'materials', target: 'lessonA', status: 'running'},
    {id: 'job-c', kind: 'materials', target: 'lessonC', status: 'queued'},
  ])
  assert.equal(running.changed, false)
  assert.deepEqual(running.trackedJobs, initialTracked)

  // When job-a fails while viewing lessonB, lessonA's failure message is recorded so returning to A shows it.
  const settled = reconcileTrackedMaterialJobs(initialTracked, {lessonC: 'old error'}, [
    {
      id: 'job-a',
      kind: 'materials',
      target: 'lessonA',
      status: 'failed',
      message: '获取 PPT 截图失败：学校服务返回错误码 5009',
    },
    {id: 'job-c', kind: 'materials', target: 'lessonC', status: 'completed'},
  ])
  assert.equal(settled.changed, true)
  assert.deepEqual(settled.trackedJobs, {})
  assert.deepEqual(settled.materialErrors, {
    lessonA: '获取 PPT 截图失败：学校服务返回错误码 5009',
  })
})
