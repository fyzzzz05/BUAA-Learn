import test from 'node:test'
import assert from 'node:assert/strict'
import {fileURLToPath} from 'node:url'
import {buildSync} from 'esbuild'

const {outputFiles: [bundle]} = buildSync({
  entryPoints: [fileURLToPath(new URL('./briefState.ts', import.meta.url))],
  bundle: true, write: false, format: 'esm', target: 'es2022',
})
const {extractPlatformBrief, resolveBriefViewState} = await import(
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
      materialError: '学校接口返回业务异常（search-ppt，业务码 5009）',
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
