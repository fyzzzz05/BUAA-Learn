import test from 'node:test'
import assert from 'node:assert/strict'
import {sameJobs} from './jobPolling.ts'

test('progress can update in place, completion and unrelated new results need fresh data', () => {
  const job = {id: 'a', status: 'queued'}
  const active = {...job, status: 'running'}
  const done = {...job, status: 'completed'}
  assert.equal(sameJobs([job], [active]), true)
  assert.equal(sameJobs([active], [{...active, progress: 0.3}]), true)
  assert.equal(sameJobs([active], [done]), false)
  assert.equal(sameJobs([active], [{...job, status: 'failed'}]), false)
  assert.equal(sameJobs([active], []), false)
  assert.equal(sameJobs([active], [active, {...done, id: 'b'}]), false)
})
