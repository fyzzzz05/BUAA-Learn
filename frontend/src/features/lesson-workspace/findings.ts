import type {FindingItem, LessonDetailPayload} from '@/app/types'

type Finding = FindingItem & {
  start?: number
  pending?: boolean
  hint?: string
}

// Keep saved notes available offline, including older analyses that only
// stored findings in timeline sections. Prefer their wording for the same cue.
export function lessonFindings(detail: LessonDetailPayload | null) {
  const analysis = detail?.analysis
  const segments = detail?.materials?.segments ?? []
  const collect = (key: 'assignments' | 'notices') => {
    const saved = analysis?.[key]
    const items: Finding[] = saved?.length ? [...saved] : [...(analysis?.sections ?? []).flatMap(s => s[key] ?? [])]
    for (const clue of detail?.clues ?? []) {
      if (clue.lesson_id !== detail?.lesson.id || clue.status === 'ignored' ||
          (clue.kind === 'homework') !== (key === 'assignments')) continue
      const ids = segments
        .filter(s => s.start >= clue.start && s.start <= clue.end && s.end <= clue.end)
        .map(s => s.id)
      const text = clue.title?.trim() || clue.quote
      if (items.some(item => item.start === undefined && (item.text === text ||
          item.text === clue.quote || item.evidence_ids?.some(id => ids.includes(id))))) continue
      items.push({
        text, start: clue.start, evidence_ids: ids, pending: clue.status === 'pending',
        hint: clue.due_hint || undefined,
      })
    }
    return items
  }
  return {assignments: collect('assignments'), notices: collect('notices')}
}
