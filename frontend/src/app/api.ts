export class ApiError extends Error {
  status: number
  constructor(status: number, message: string) {
    super(message)
    this.status = status
  }
}

export async function api<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers)
  if (init.method && init.method !== 'GET' && init.method !== 'HEAD') {
    headers.set('X-BUAA-Local', '1')
  }
  if (init.body && typeof init.body === 'string' && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json')
  }
  const res = await fetch(`/api${path}`, {...init, headers, cache: 'no-store'})
  const contentType = res.headers.get('content-type') || ''
  const data = contentType.includes('application/json')
    ? await res.json().catch(() => null)
    : await res.text().catch(() => '')

  if (!res.ok) {
    const detail = typeof data === 'object' && data !== null && 'detail' in data
      ? String((data as {detail: unknown}).detail)
      : typeof data === 'string' && data.trim()
        ? data.trim()
        : `请求失败（HTTP ${res.status}）`
    throw new ApiError(res.status, detail)
  }
  return data as T
}
