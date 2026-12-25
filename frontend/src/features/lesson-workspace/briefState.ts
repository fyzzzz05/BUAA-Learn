import type {JobItem, LessonMaterials, PlatformChapter} from '@/app/types'

export interface PlatformBriefContent {
  chapters: PlatformChapter[]
  overview: string
  keywords: string[]
  keyPoints: string[]
  qaPairs: {question: string; answer: string}[]
  hasBrief: boolean
}

export type BriefViewState =
  | 'brief'
  | 'loading'
  | 'no_materials'
  | 'error'
  | 'no_summary'
  | 'no_recording'
  | 'login_required'
  | 'unfetched'

export function isNoMaterialsMessage(message: string): boolean {
  const trimmed = message.trim()
  return (
    trimmed === '本节暂无课堂材料' ||
    trimmed === '暂无课堂材料' ||
    trimmed === '课堂材料尚不可用'
  )
}

export function isNoRecordingCourseMessage(message: string): boolean {
  return message.includes('未开通课堂录播')
}

export interface TrackedMaterialJobUpdate {
  trackedJobs: Record<string, string>
  materialErrors: Record<string, string>
  changed: boolean
}

export function reconcileTrackedMaterialJobs(
  trackedJobs: Record<string, string>,
  materialErrors: Record<string, string>,
  jobs: JobItem[] | undefined,
): TrackedMaterialJobUpdate {
  if (!jobs?.length) return {trackedJobs, materialErrors, changed: false}
  let nextTracked = trackedJobs
  let nextErrors = materialErrors
  let changed = false

  for (const [lessonId, jobId] of Object.entries(trackedJobs)) {
    const job = jobs.find(item => item.id === jobId)
    if (!job || job.status === 'queued' || job.status === 'running') continue
    if (!changed) {
      nextTracked = {...trackedJobs}
      nextErrors = {...materialErrors}
      changed = true
    }
    delete nextTracked[lessonId]
    if (job.status === 'failed' || job.status === 'interrupted') {
      nextErrors[lessonId] = job.message || '获取课堂材料失败'
    } else if (job.status === 'completed') {
      delete nextErrors[lessonId]
    }
  }

  return {trackedJobs: nextTracked, materialErrors: nextErrors, changed}
}

export function extractPlatformBrief(materials?: LessonMaterials | null): PlatformBriefContent {
  const chapters = materials?.platform_chapters ?? []
  const summary = materials?.platform_summary
  const overview = summary?.overview?.trim() ?? ''
  const keywords = (summary?.keywords ?? []).map(item => item.trim()).filter(Boolean)
  const keyPoints = (summary?.key_points ?? []).map(item => item.trim()).filter(Boolean)
  const qaPairs = (summary?.qa_pairs ?? [])
    .map(pair => ({
      question: pair.question?.trim() ?? '',
      answer: pair.answer?.trim() ?? '',
    }))
    .filter(pair => Boolean(pair.question && pair.answer))

  const hasBrief = Boolean(
    chapters.length > 0 ||
      overview ||
      keywords.length > 0 ||
      keyPoints.length > 0 ||
      qaPairs.length > 0,
  )

  return {chapters, overview, keywords, keyPoints, qaPairs, hasBrief}
}

export function resolveBriefViewState(input: {
  hasBrief: boolean
  hasMaterials: boolean
  busyLesson: boolean
  materialError: string
  hasRecording: boolean
  loggedIn: boolean
}): BriefViewState {
  if (input.hasBrief) return 'brief'
  if (input.busyLesson && !input.hasMaterials) return 'loading'
  if (input.materialError && !input.hasMaterials) {
    return isNoMaterialsMessage(input.materialError) ? 'no_materials' : 'error'
  }
  if (input.hasMaterials) return 'no_summary'
  if (!input.hasRecording) return 'no_recording'
  if (!input.loggedIn) return 'login_required'
  return 'unfetched'
}
