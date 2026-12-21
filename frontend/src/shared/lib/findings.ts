import type {ClueItem, NoticeItem, TaskItem} from '@/app/types'

// Match whole clauses only. A short fragment inside another assignment is insufficient.
export function quotedFinding(text: string, quote: string) {
  const normalize = (s: string) => s.replace(/[。！？.!?\s]+$/gu, '').trim()
  const target = normalize(text)
  return Boolean(target) && (normalize(quote) === target ||
    quote.split(/[，。！？,;；\n]/u).some(part => normalize(part) === target))
}

// Keep the user's task (including its completion state) when a new note repeats the same cue.
// This projection never deletes or modifies either stored record.
export function visibleTasks(tasks: TaskItem[]) {
  const promoted = tasks.filter(t => t.source_clue_id && t.source_kind === 'homework')
  return tasks.filter(t => t.source_clue_id || !promoted.some(c =>
    c.course_id === t.course_id && c.lesson_id === t.lesson_id && c.start != null &&
    t.source_starts?.includes(c.start) && (t.text === c.text || quotedFinding(t.text, c.source_quote ?? ''))))
}

export function visibleNotices(notices: NoticeItem[], confirmed: ClueItem[]) {
  return notices.filter(n => !confirmed.some(c =>
    c.kind !== 'homework' && c.lesson_id === n.lesson_id && c.course_id === n.course_id &&
    (!n.source_starts?.length || n.source_starts.includes(c.start)) &&
    (n.text === c.title || quotedFinding(n.text, c.quote))))
}
