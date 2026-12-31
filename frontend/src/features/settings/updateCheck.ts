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

export interface ReleaseHighlightSection {
  heading?: string
  items: string[]
}

const KNOWN_SECTION_HEADINGS = new Set([
  '新增',
  '修复',
  '优化',
  '改进',
  '修复与优化',
  '优化与修复',
  '变更',
  '新特性',
  'Added',
  'Fixed',
  'Changed',
  'Improvements',
])

const SKIP_SECTION_HEADINGS = new Set(['安装包', '下载', '校验', 'Downloads', 'Installers', 'Checksums'])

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
  // Prefer bold headline (`**标题**（#123）：详细说明…`) or plain `标题（#123）：详细说明…`.
  const boldLead = raw.match(/^(?:\*\*([^*]+)\*\*|__([^_]+)__)\s*(?:[（(][^）)]*[）)])?\s*[：:]/)
  if (boldLead) {
    const title = cleanMarkdownInline(boldLead[1] || boldLead[2] || '')
    if (title) return title
  }
  const cleaned = cleanMarkdownInline(raw)
  const plainLead = cleaned.match(/^([^：:]{4,32}?)\s*[：:]/)
  if (plainLead) {
    const title = plainLead[1]?.trim()
    if (title) return title
  }
  let text = cleaned
  if (text.length > 34) {
    const firstClause = text.split(/[；;。]/)[0]?.trim()
    if (firstClause && firstClause.length >= 6) {
      text = firstClause
    }
  }
  if (text.length > 34) {
    text = `${text.slice(0, 33).trimEnd()}…`
  }
  return text
}

function isBoilerplateLine(line: string): boolean {
  const lower = line.toLowerCase()
  return (
    lower.startsWith('full changelog:') ||
    lower.includes('sha256') ||
    lower.startsWith('sha-256') ||
    lower.startsWith('构建记录') ||
    lower.startsWith('下载后请将安装包') ||
    /^[-*_]{3,}$/.test(line) ||
    line.startsWith('|')
  )
}

/** Parse release notes into concise Markdown-like sections for the update card. */
export function extractReleaseSections(
  notes: string | null | undefined,
  maxItems = 4,
): ReleaseHighlightSection[] {
  if (!notes || maxItems <= 0) return []
  const sections: ReleaseHighlightSection[] = []
  let currentHeading: string | undefined
  let skipCurrentSection = false
  let total = 0
  const seen = new Set<string>()
  let inCodeFence = false

  const pushItem = (text: string) => {
    if (!text || isBoilerplateLine(text) || seen.has(text) || total >= maxItems) return
    seen.add(text)
    total += 1
    const last = sections[sections.length - 1]
    if (last && last.heading === currentHeading) {
      last.items.push(text)
    } else {
      sections.push({heading: currentHeading, items: [text]})
    }
  }

  for (const rawLine of notes.split(/\r?\n/)) {
    const trimmed = rawLine.trim()
    if (trimmed.startsWith('```')) {
      inCodeFence = !inCodeFence
      continue
    }
    if (inCodeFence || !trimmed || isBoilerplateLine(trimmed)) {
      continue
    }

    const headingMatch = trimmed.match(/^#{1,6}\s+(.+)$/)
    if (headingMatch) {
      const label = cleanMarkdownInline(headingMatch[1])
      if (SKIP_SECTION_HEADINGS.has(label)) {
        skipCurrentSection = true
      } else if (KNOWN_SECTION_HEADINGS.has(label)) {
        skipCurrentSection = false
        currentHeading = label
      } else {
        skipCurrentSection = false
      }
      continue
    }

    if (SKIP_SECTION_HEADINGS.has(trimmed)) {
      skipCurrentSection = true
      continue
    }
    if (KNOWN_SECTION_HEADINGS.has(trimmed)) {
      skipCurrentSection = false
      currentHeading = trimmed
      continue
    }
    if (skipCurrentSection) continue

    const bulletMatch = trimmed.match(/^(?:[-*•+]|\d+[.)])\s+(.+)$/)
    const candidate = summarizeHighlight(bulletMatch ? bulletMatch[1] : trimmed)
    pushItem(candidate)
    if (total >= maxItems) break
  }

  return sections
}

/** Extract concise user-facing highlights from GitHub Release markdown notes. */
export function extractReleaseHighlights(notes: string | null | undefined, maxItems = 4): string[] {
  return extractReleaseSections(notes, maxItems).flatMap(section => section.items)
}
