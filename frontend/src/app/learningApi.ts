import {api} from './api'

type LessonAction = 'open' | 'materials' | 'analyze' | 'slides/export'
type LessonFile = 'subtitles.vtt' | 'transcript.txt' | 'export' | 'slides/pdf'

export function lessonPath(id: string, action?: LessonAction) {
  return '/lessons/' + encodeURIComponent(id) + (action ? '/' + action : '')
}

export function lessonFile(id: string, file: LessonFile) {
  return '/api' + lessonPath(id) + '/' + file
}

export interface LibraryItem {
  id: string
  course: string
  filename: string
  kind: 'pack' | 'slides' | 'notes' | 'transcript'
  available: boolean
  created_at: string | null
}

const filePath = (id: string) => '/library/' + encodeURIComponent(id)

export const libraryApi = {
  list: (signal: AbortSignal) => api<{files: LibraryItem[]}>('/library', {signal}),
  preview: (id: string, signal: AbortSignal) => api<string>(filePath(id), {signal}),
  url: (id: string) => '/api' + filePath(id),
}
