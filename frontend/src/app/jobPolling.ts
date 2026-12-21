import type {JobItem} from './types'

export const isActive = (job: JobItem) => job.status === 'queued' || job.status === 'running'

// A task can arrive and finish between two polls (e.g. automatic notes).
// Only use a lightweight progress update while the same tasks are in flight.
export function sameJobs(previous: JobItem[], next: JobItem[]) {
  if (previous.length !== next.length) return false
  const statuses = new Map(previous.map(job => [job.id, job.status]))
  return next.every(job => statuses.get(job.id) === job.status ||
    (statuses.get(job.id) === 'queued' && job.status === 'running'))
}
