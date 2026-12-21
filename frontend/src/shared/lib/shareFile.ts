import {ApiError, api} from '@/app/api'

/**
 * On mobile WebViews supporting Web Share Level 2 (e.g. Android System WebView),
 * share exported course materials via the native share sheet so users can send
 * them directly to external AI apps. Falls back silently to normal download on
 * desktop or unsupported platforms.
 */
export function canNativeShareFiles(): boolean {
  if (typeof navigator === 'undefined') return false
  return typeof navigator.share === 'function' && typeof navigator.canShare === 'function'
}

export async function shareOrDownloadUrl(
  url: string,
  filename: string,
  mimeType: string,
  title: string,
): Promise<'shared' | 'cancelled' | 'fallback'> {
  if (!canNativeShareFiles()) return 'fallback'
  if (typeof window !== 'undefined' && window.innerWidth > 768) return 'fallback'

  try {
    const res = await fetch(url, {cache: 'no-store'})
    if (!res.ok) return 'fallback'
    const blob = await res.blob()
    const file = new File([blob], filename, {type: blob.type || mimeType})
    if (!navigator.canShare({files: [file]})) return 'fallback'
    await navigator.share({title, files: [file]})
    return 'shared'
  } catch (err) {
    if (err instanceof DOMException && err.name === 'AbortError') {
      return 'cancelled'
    }
    return 'fallback'
  }
}

export interface SaveFileResult {
  status: 'saved' | 'shared' | 'cancelled' | 'fallback'
  filename?: string
  directory?: string
}

export async function saveOrDownloadFile(
  url: string,
  filename: string,
  mimeType: string,
  title: string,
  canPickSavePath = false,
): Promise<SaveFileResult> {
  if (canPickSavePath) {
    try {
      const res = await api<{
        saved?: boolean
        cancelled?: boolean
        filename?: string
        directory?: string
      }>('/files/save', {
        method: 'POST',
        body: JSON.stringify({source: url}),
      })
      if (res.cancelled) return {status: 'cancelled'}
      if (res.saved) {
        return {
          status: 'saved',
          filename: res.filename || filename,
          directory: res.directory || '',
        }
      }
      return {status: 'fallback'}
    } catch (err) {
      if (err instanceof ApiError && err.status === 501) {
        // Fall through to native share or browser download.
      } else {
        throw err
      }
    }
  }
  const shared = await shareOrDownloadUrl(url, filename, mimeType, title)
  return {status: shared}
}

export function formatSavedMessage(result: SaveFileResult, fallbackName: string): string {
  const name = result.filename || fallbackName
  return result.directory ? `已保存到「${result.directory}」：${name}` : `已保存：${name}`
}
