import type {FindingItem, LessonDetailPayload} from '@/app/types'

import {quotedFinding} from '../../shared/lib/findings'

type Finding = FindingItem & {
  start?: number
  pending?: boolean
  hint?: string
}

export interface LessonFindingsOptions {
  includeUnrefinedClues?: boolean
}

// Keep saved notes available offline, including older analyses that only
// stored findings in timeline sections. Prefer their wording for the same cue.
export function lessonFindings(detail: LessonDetailPayload | null, options?: LessonFindingsOptions) {
  const includeUnrefinedClues = options?.includeUnrefinedClues ?? true
  const analysis = detail?.analysis
  const segments = detail?.materials?.segments ?? []
  const collect = (key: 'assignments' | 'notices') => {
    const saved = analysis?.[key]
    const items: Finding[] = saved?.length ? [...saved] : [...(analysis?.sections ?? []).flatMap(s => s[key] ?? [])]
    for (const clue of detail?.clues ?? []) {
      if (clue.lesson_id !== detail?.lesson.id || clue.status === 'ignored' ||
          (clue.kind === 'homework') !== (key === 'assignments')) continue
      if (!includeUnrefinedClues && !clue.refined && clue.status === 'pending') continue
      const ids = segments
        .filter(s => s.start >= clue.start && s.start <= clue.end && s.end <= clue.end)
        .map(s => s.id)
      const text = clue.title?.trim() || clue.quote
      const savedItem = items.find(item => item.start === undefined && (item.text === text ||
        item.evidence_ids?.some(id => ids.includes(id)) ||
        (!item.evidence_ids?.length && quotedFinding(item.text, clue.quote))))
      if (savedItem) {
        // Legacy analyses may have no evidence IDs. Link the saved wording back to the local cue.
        if (!savedItem.evidence_ids?.length && ids.length) {
          items[items.indexOf(savedItem)] = {...savedItem, start: clue.start, evidence_ids: ids}
        }
        continue
      }
      items.push({
        text, start: clue.start, evidence_ids: ids, pending: clue.status === 'pending',
        hint: clue.due_hint || undefined,
      })
    }
    return items
  }
  return {assignments: collect('assignments'), notices: collect('notices')}
}
