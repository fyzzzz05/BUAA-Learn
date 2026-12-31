import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import test from 'node:test'
import {transformSync} from 'esbuild'

const source = readFileSync(new URL('./diagnostics.ts', import.meta.url), 'utf8')
const {code} = transformSync(source, {loader: 'ts', format: 'esm', target: 'es2022'})
const {formatSanitizedDiagnostics} = await import(
  `data:text/javascript;base64,${Buffer.from(code).toString('base64')}`
)

test('formats auth recording status, failed jobs, and sanitized school API events', () => {
  const report = formatSanitizedDiagnostics({
    appInfo: {
      version: '0.5.0',
      runtime: 'tauri',
      platform: 'windows',
      arch: 'x86_64',
      can_open_data_dir: true,
    },
    state: {
      semester: {id: '2026-2027-1'},
      courses: [{id: 'c1', name: 'Operations Research'}],
      automations: [{course_id: 'c1', enabled: true, auto_analyze: false}],
      model: {ready: false, model: ''},
      auth: {
        state: 'connected',
        logged_in: true,
        recording_authorized: true,
        message: '已连接教学空间与录播系统',
        profile: {owner: '23371234', name: '张三'},
      },
      jobs: [],
    },
    schoolDiagnostics: {
      auth: {
        state: 'connected',
        logged_in: true,
        recording_authorized: true,
        message: '已连接教学空间与录播系统',
      },
      failed_jobs: [
        {
          kind: 'materials',
          status: 'failed',
          updated_at: '2026-12-31T03:56:00Z',
          target_label: 'Operations Research · 第16周',
          message: '获取课次资源失败：当前课程未开放回放（错误码 4003）',
        },
      ],
      school_events: [
        {
          timestamp: '2026-12-31T03:56:00Z',
          endpoint: 'get-sub-info',
          http_status: 200,
          business_code: 4003,
          error_kind: 'business',
          shape: 'obj{code:num,data:null,msg:str}',
          detail: '当前课程未开放回放',
        },
      ],
    },
  })

  assert.match(report, /recording_authorized=yes/)
  assert.match(report, /Recent failed jobs \(1\):/)
  assert.match(report, /Operations Research · 第16周/)
  assert.match(report, /Recent school API errors \(1\):/)
  assert.match(report, /get-sub-info \| kind=business \| http=200 \| code=4003 \| shape=obj\{code:num,data:null,msg:str\} \| detail=当前课程未开放回放/)
  assert.equal(report.includes('23371234'), false)
  assert.equal(report.includes('张三'), false)
})

test('falls back to store jobs when school diagnostics endpoint is unavailable', () => {
  const report = formatSanitizedDiagnostics({
    appInfo: null,
    navigatorPlatform: 'MacIntel',
    state: {
      semester: {id: '2026-2027-1'},
      courses: [],
      automations: [],
      model: {ready: true, model: 'deepseek-chat'},
      auth: {
        state: 'connected',
        logged_in: true,
        recording_authorized: false,
        message: '录播授权已过期，请重新登录',
        profile: {},
      },
      jobs: [
        {
          id: 'j1',
          kind: 'batch-fetch',
          target_label: '工程伦理',
          status: 'failed',
          updated_at: '2026-12-31T03:56:00Z',
          message: '获取课次资源失败：学号 23371234 / SY2306123 无权限（错误码 4003）',
        },
        {
          id: 'j2',
          kind: 'sync',
          status: 'completed',
          updated_at: '2026-12-31T03:57:00Z',
          message: '同步完成',
        },
      ],
    },
    schoolDiagnostics: null,
  })

  assert.match(report, /recording_authorized=no/)
  assert.match(report, /Recent failed jobs \(1\):/)
  assert.match(report, /工程伦理/)
  assert.match(report, /\[redacted\]/)
  assert.match(report, /4003/)
  assert.equal(report.includes('23371234'), false)
  assert.equal(report.includes('SY2306123'), false)
  assert.equal(report.includes('同步完成'), false)
  assert.match(report, /Recent school API errors: none/)
})
