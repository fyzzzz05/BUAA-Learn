import type {AppInfo, AppStatePayload, JobItem} from '../../app/types'

export interface SchoolDiagnosticEvent {
  timestamp: string
  endpoint: string
  http_status?: number
  business_code?: number
  error_kind: string
  shape: string
  detail?: string
}

export interface SanitizedFailedJob {
  kind: string
  status: string
  updated_at?: string
  target_label?: string
  message?: string
}

export interface SchoolDiagnosticsResponse {
  auth?: {
    state?: string
    logged_in?: boolean
    recording_authorized?: boolean
    message?: string
  }
  failed_jobs?: SanitizedFailedJob[]
  school_events?: SchoolDiagnosticEvent[]
}

function compactText(raw?: string | null): string {
  return (raw ?? '').replace(/\s+/g, ' ').trim()
}

export function redactDiagnosticText(raw?: string | null): string {
  const normalized = compactText(raw)
  if (!normalized) return ''
  if (/<html|<!doctype/i.test(normalized)) return '[html]'
  return normalized
    .replace(/https?:\/\/\S+/gi, '[redacted]')
    .replace(/\b(bearer|token|signature|ticket|cookie|password|access_token|sessionid)\s*[:=]?\s*\S+/gi, '[redacted]')
    .replace(/<[^>]*>/g, '[redacted]')
    .replace(/[A-Za-z0-9_-]{24,}/g, '[redacted]')
    .replace(/[A-Za-z]{0,4}\d{7,}[A-Za-z0-9_-]*/g, '[redacted]')
    .slice(0, 160)
}

function fallbackFailedJobs(jobs?: JobItem[]): SanitizedFailedJob[] {
  if (!Array.isArray(jobs)) return []
  return jobs
    .filter(job => job.status === 'failed' || job.status === 'interrupted')
    .sort((a, b) => (b.updated_at ?? '').localeCompare(a.updated_at ?? ''))
    .slice(0, 10)
    .map(job => ({
      kind: job.kind,
      status: job.status,
      updated_at: job.updated_at,
      target_label: job.target_label,
      message: job.message,
    }))
}

export function formatSanitizedDiagnostics(input: {
  state: AppStatePayload | null | undefined
  appInfo: AppInfo | null | undefined
  schoolDiagnostics?: SchoolDiagnosticsResponse | null
  navigatorPlatform?: string
}): string {
  const {state, appInfo, schoolDiagnostics, navigatorPlatform} = input
  const coursesCount = state?.courses.length ?? 0
  const automationsOn = (state?.automations ?? []).filter(a => a.enabled).length
  const runtime = appInfo ? `Tauri v${appInfo.version}` : 'Tauri'
  const platform = appInfo
    ? `${appInfo.platform} ${appInfo.arch}`
    : navigatorPlatform || 'unknown'

  const loggedIn = schoolDiagnostics?.auth?.logged_in ?? state?.auth?.logged_in ?? false
  const recordingAuthorized =
    schoolDiagnostics?.auth?.recording_authorized ?? state?.auth?.recording_authorized ?? false
  const authState = schoolDiagnostics?.auth?.state ?? state?.auth?.state ?? 'unknown'
  const authMessage = redactDiagnosticText(schoolDiagnostics?.auth?.message ?? state?.auth?.message)

  const failedJobs =
    schoolDiagnostics?.failed_jobs !== undefined
      ? schoolDiagnostics.failed_jobs.slice(0, 10)
      : fallbackFailedJobs(state?.jobs)
  const schoolEvents = (schoolDiagnostics?.school_events ?? []).slice(0, 20)

  const lines = [
    'BUAA Learn Diagnostics (Sanitized)',
    `- Runtime: ${runtime}`,
    `- Platform: ${platform}`,
    `- Semester: ${state?.semester?.id || 'unset'}`,
    `- Courses: ${coursesCount} (Automations enabled: ${automationsOn})`,
    `- Model configured: ${state?.model.ready ? 'yes' : 'no'} (${state?.model.model || 'none'})`,
    `- Auth: logged_in=${loggedIn ? 'yes' : 'no'}, recording_authorized=${recordingAuthorized ? 'yes' : 'no'}, state=${authState}${authMessage ? ` (${authMessage})` : ''}`,
  ]

  if (failedJobs.length === 0) {
    lines.push('- Recent failed jobs: none')
  } else {
    lines.push(`- Recent failed jobs (${failedJobs.length}):`)
    for (const job of failedJobs) {
      const time = compactText(job.updated_at) || 'unknown-time'
      const label = redactDiagnosticText(job.target_label)
      const msg = redactDiagnosticText(job.message) || job.status
      lines.push(`  - [${time}] ${job.kind}${label ? ` (${label})` : ''}: ${msg}`)
    }
  }

  if (schoolEvents.length === 0) {
    lines.push('- Recent school API errors: none')
  } else {
    lines.push(`- Recent school API errors (${schoolEvents.length}):`)
    for (const ev of schoolEvents) {
      const parts = [
        `[${compactText(ev.timestamp) || 'unknown-time'}] ${ev.endpoint}`,
        `kind=${ev.error_kind}`,
      ]
      if (ev.http_status !== undefined) parts.push(`http=${ev.http_status}`)
      if (ev.business_code !== undefined) parts.push(`code=${ev.business_code}`)
      if (ev.shape) parts.push(`shape=${compactText(ev.shape)}`)
      const detail = redactDiagnosticText(ev.detail)
      if (detail) parts.push(`detail=${detail}`)
      lines.push(`  - ${parts.join(' | ')}`)
    }
  }

  return lines.join('\n')
}
