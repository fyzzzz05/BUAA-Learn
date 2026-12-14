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
