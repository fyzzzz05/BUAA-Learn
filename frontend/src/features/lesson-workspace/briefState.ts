import type {LessonMaterials, PlatformChapter} from '@/app/types'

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
  | 'error'
  | 'no_summary'
  | 'no_recording'
  | 'login_required'
  | 'unfetched'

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
  if (input.materialError && !input.hasMaterials) return 'error'
  if (input.hasMaterials) return 'no_summary'
  if (!input.hasRecording) return 'no_recording'
  if (!input.loggedIn) return 'login_required'
  return 'unfetched'
}
