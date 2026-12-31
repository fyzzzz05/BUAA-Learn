import type {AppUpdate} from '@/app/types'

export const UPDATE_CHECK_STORAGE_KEY = 'buaa-update-check-v1'
export const UPDATE_DISMISSED_STORAGE_KEY = 'buaa-update-dismissed-v1'
export const UPDATE_CHECK_INTERVAL_MS = 5 * 60 * 1000
export const UPDATE_BACKGROUND_CHECK_INTERVAL_MS = 60 * 60 * 1000

export interface CachedUpdateCheck {
  checkedAt: number
  currentVersion: string
  result: AppUpdate | null
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value)
}

function isCachedEntry(value: unknown): value is CachedUpdateCheck {
  if (!isRecord(value)) return false
  return (
    typeof value.checkedAt === 'number' &&
    Number.isFinite(value.checkedAt) &&
    typeof value.currentVersion === 'string' &&
    value.currentVersion.length > 0 &&
    (value.result === null ||
      (isRecord(value.result) &&
        typeof value.result.current_version === 'string' &&
        typeof value.result.update_available === 'boolean'))
  )
}

/** Return cached update metadata only when it matches the running app version. */
export function readCachedUpdate(cache: unknown, currentVersion: string): AppUpdate | null {
  if (!currentVersion || !isCachedEntry(cache)) return null
  if (cache.currentVersion !== currentVersion) return null
  if (!cache.result || cache.result.current_version !== currentVersion) return null
  return cache.result
}

/** Check on each app launch with a short 5-minute cooldown to avoid burst API calls. */
export function shouldRunSilentUpdateCheck(
  cache: unknown,
  currentVersion: string,
  now = Date.now(),
): boolean {
  if (!currentVersion) return false
  if (!isCachedEntry(cache)) return true
  if (cache.currentVersion !== currentVersion) return true
  if (cache.result && cache.result.current_version !== currentVersion) return true
  if (now < cache.checkedAt) return true
  return now - cache.checkedAt >= UPDATE_CHECK_INTERVAL_MS
}

export function isUpdateDismissed(
  dismissedVersion: unknown,
  latestVersion: string | null | undefined,
): boolean {
  return (
    typeof dismissedVersion === 'string' &&
    Boolean(latestVersion) &&
    dismissedVersion === latestVersion
  )
}

function cleanMarkdownInline(line: string): string {
  return line
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/`([^`]+)`/g, '$1')
    .replace(/\*\*([^*]+)\*\*/g, '$1')
    .replace(/__([^_]+)__/g, '$1')
    .replace(/[（(]\s*#\d+(?:\s*[、,，]\s*#\d+)*\s*[）)]/g, '')
    .replace(/\s+/g, ' ')
    .trim()
}

function summarizeHighlight(raw: string): string {
  // Prefer the bold headline in changelog bullets (`**标题**（#123）：详细说明…`).
  const boldLead = raw.match(/^(?:\*\*([^*]+)\*\*|__([^_]+)__)\s*(?:[（(][^）)]*[）)])?\s*[：:]/)
  if (boldLead) {
    const title = cleanMarkdownInline(boldLead[1] || boldLead[2] || '')
    if (title) return title
  }
  let text = cleanMarkdownInline(raw)
  if (text.length > 36) {
    const firstClause = text.split(/[；;。]/)[0]?.trim()
    if (firstClause && firstClause.length >= 6) {
      text = firstClause
    }
  }
  if (text.length > 36) {
    text = `${text.slice(0, 35).trimEnd()}…`
  }
  return text
}

function isBoilerplateLine(line: string): boolean {
  const lower = line.toLowerCase()
  return (
    lower.startsWith('full changelog:') ||
    lower.includes('sha256') ||
    lower.startsWith('sha-256') ||
    /^[-*_]{3,}$/.test(line) ||
    line.startsWith('|')
  )
}

/** Extract concise user-facing highlights from GitHub Release markdown notes. */
export function extractReleaseHighlights(notes: string | null | undefined, maxItems = 3): string[] {
  if (!notes || maxItems <= 0) return []
  const bullets: string[] = []
  const fallback: string[] = []
  const seen = new Set<string>()
  let inCodeFence = false

  for (const rawLine of notes.split(/\r?\n/)) {
    const trimmed = rawLine.trim()
    if (trimmed.startsWith('```')) {
      inCodeFence = !inCodeFence
      continue
    }
    if (inCodeFence || !trimmed || trimmed.startsWith('#') || isBoilerplateLine(trimmed)) {
      continue
    }

    const bulletMatch = trimmed.match(/^(?:[-*•+]|\d+[.)])\s+(.+)$/)
    if (bulletMatch) {
      const text = summarizeHighlight(bulletMatch[1])
      if (text && !isBoilerplateLine(text) && !seen.has(text)) {
        seen.add(text)
        bullets.push(text)
        if (bullets.length >= maxItems) break
      }
      continue
    }

    if (fallback.length < maxItems) {
      const text = summarizeHighlight(trimmed)
      if (text && !isBoilerplateLine(text) && !seen.has(text)) {
        seen.add(text)
        fallback.push(text)
      }
    }
  }

  return bullets.length > 0 ? bullets : fallback.slice(0, maxItems)
}
