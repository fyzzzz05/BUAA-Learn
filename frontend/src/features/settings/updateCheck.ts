import type {AppUpdate} from '@/app/types'

export const UPDATE_CHECK_STORAGE_KEY = 'buaa-update-check-v1'
export const UPDATE_CHECK_INTERVAL_MS = 24 * 60 * 60 * 1000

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

/** Throttle silent update checks to once every 24h per installed version. */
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
