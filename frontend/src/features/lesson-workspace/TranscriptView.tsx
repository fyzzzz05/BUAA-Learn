import {memo, useDeferredValue, useLayoutEffect, useMemo, useRef, useState} from 'react'
import {FileText, Search} from 'lucide-react'
import type {TranscriptSegment} from '@/app/types'
import {formatClock} from '@/shared/lib/format'
import {EmptyState} from '@/shared/ui/workbench'

// Keep the initial mount small. Once scrolling, refill the buffer before a fast
// trackpad gesture can cross the edge of the rendered slice.
const VIRTUAL_OVERSCAN = 32
const VIRTUAL_BUFFER = 16
const INITIAL_ROWS = 20

function findOffsetIndex(offsets: Float64Array, targetY: number): number {
  let lo = 0
  let hi = offsets.length - 2
  if (hi < 0) return 0
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1
    if (offsets[mid] <= targetY) {
      lo = mid
    } else {
      hi = mid - 1
    }
  }
  return lo
}

function estimateOffsets(segments: TranscriptSegment[], width: number) {
  const offsets = new Float64Array(segments.length + 1)
  // 66px timestamp, 14px gap, 12px padding on both sides. Only unseen rows
  // use this approximation, so Latin text and CJK line breaks can differ.
  const chars = Math.max(1, Math.floor((width - 104) / 14))
  for (let i = 0; i < segments.length; i++) {
    const lines = Math.max(1, Math.ceil(segments[i].text.length / chars))
    offsets[i + 1] = offsets[i] + 20 + 24 * lines
  }
  return offsets
}

type TranscriptProps = {
  segments: TranscriptSegment[]
  activeSegmentId: string | null
  onJump: (seconds: number, segId?: string) => void
}

const TranscriptRow = memo(function TranscriptRow({
  segment,
  active,
  onJump,
}: {
  segment: TranscriptSegment
  active: boolean
  onJump: TranscriptProps['onJump']
}) {
  return (
    <button
      type="button"
      className={`wb-transcript-row is-clickable ${active ? 'is-active' : ''}`}
      onClick={() => onJump(segment.start, segment.id)}
    >
      <time>{formatClock(segment.start)}</time>
      <p>{segment.text}</p>
    </button>
  )
})

function TranscriptWindow({
  segments,
  activeSegmentId,
  onJump,
  searching,
}: TranscriptProps & {searching: boolean}) {
  const viewport = useRef<HTMLDivElement>(null)
  const spacer = useRef<HTMLDivElement>(null)
  const rows = useRef<HTMLDivElement>(null)
  const count = segments.length
  const target = useMemo(() => {
    if (searching || !activeSegmentId) return 0
    return Math.max(0, segments.findIndex(s => s.id === activeSegmentId))
  }, [segments, searching, activeSegmentId])
  const [range, setRange] = useState(() => ({
    start: Math.max(0, target - INITIAL_ROWS / 2),
    end: Math.min(count, target + INITIAL_ROWS),
  }))
  const {start, end} = range
  const metrics = useRef<{
    width: number
    start: number
    end: number
    offsets: Float64Array
  } | null>(null)

  useLayoutEffect(() => {
    const el = viewport.current!
    const list = rows.current!
    const space = spacer.current!
    let height: number

    function updateRange(top: number, buffer: number) {
      const offsets = metrics.current!.offsets
      const first = findOffsetIndex(offsets, top)
      const last = findOffsetIndex(offsets, top + height)
      const nearStart = start > 0 && first < start + buffer
      const nearEnd = end < count && last >= end - buffer
      if (nearStart || nearEnd) {
        setRange({
          start: Math.max(0, first - VIRTUAL_OVERSCAN),
          end: Math.min(count, last + VIRTUAL_OVERSCAN + 1),
        })
      }
    }

    function measure() {
      const width = el.clientWidth
      height = el.clientHeight
      const prev = metrics.current
      const top = el.scrollTop
      // During fast reverse scrolling, the first visible row may have been
      // outside the old window. Anchor to a row shared by both slices instead.
      const overlapStart = Math.max(start, prev?.start ?? 0)
      const overlapEnd = Math.min(end, prev?.end ?? 0)
      const first = prev ? findOffsetIndex(prev.offsets, top) : target
      const anchor = overlapStart < overlapEnd
        ? Math.max(overlapStart, Math.min(first, overlapEnd - 1))
        : first
      const oldY = prev?.offsets[anchor] ?? 0

      // Estimates only size the unvisited portion. Measure the entire mounted slice in
      // one layout read, before paint, including fractional CSS pixels and wrapping.
      const offsets = prev?.width === width ? prev.offsets : estimateOffsets(segments, width)
      metrics.current = {width, start, end, offsets}
      const oldEnd = offsets[end]
      for (let i = start; i < end; i++) {
        offsets[i + 1] = offsets[i] + list.children[i - start].getBoundingClientRect().height
      }
      const delta = offsets[end] - oldEnd
      if (delta) {
        for (let i = end + 1; i <= count; i++) offsets[i] += delta
      }
      space.style.height = `${offsets[count]}px`
      list.style.top = `${offsets[start]}px`

      // Preserve the first visible row when prepending unseen rows or rewrapping.
      if (!prev) el.scrollTop = Math.max(0, offsets[target] - height * 0.42)
      else if (offsets[anchor] !== oldY) el.scrollTop = top + offsets[anchor] - oldY
      updateRange(el.scrollTop, 1)
    }

    measure()
    let lastTop = el.scrollTop
    const onScroll = () => {
      if (lastTop === el.scrollTop) return
      lastTop = el.scrollTop
      updateRange(lastTop, VIRTUAL_BUFFER)
    }
    el.addEventListener('scroll', onScroll, {passive: true})
    const observer = new ResizeObserver(() => {
      if (el.clientWidth !== metrics.current!.width || el.clientHeight !== height) measure()
    })
    observer.observe(el)
    return () => {
      observer.disconnect()
      el.removeEventListener('scroll', onScroll)
    }
  }, [start, end, count, segments, target])

  return (
    <div ref={viewport} className="wb-transcript-viewport">
      <div ref={spacer} className="wb-transcript-spacer">
        <div ref={rows} className="wb-transcript-window">
          {segments.slice(start, end).map(segment => (
            <TranscriptRow
              key={segment.id}
              segment={segment}
              active={segment.id === activeSegmentId}
              onJump={onJump}
            />
          ))}
        </div>
      </div>
    </div>
  )
}

export const TranscriptView = memo(function TranscriptView({segments, activeSegmentId, onJump}: TranscriptProps) {
  const [query, setQuery] = useState('')
  const deferredQuery = useDeferredValue(query)
  const search = deferredQuery.trim().toLocaleLowerCase()
  const filtered = useMemo(() => {
    if (!search) return segments
    return segments.filter(s => s.text.toLocaleLowerCase().includes(search))
  }, [segments, search])

  return (
    <div className="wb-transcript-pane">
      <div className="wb-transcript-bar">
        <div className="wb-search-input">
          <Search size={15} aria-hidden="true" />
          <input
            type="text"
            value={query}
            onChange={e => setQuery(e.target.value)}
            placeholder="在课堂原话中搜索关键词…"
            aria-label="查找课堂原话"
          />
        </div>
        <span className="wb-filter-count">
          {deferredQuery.trim()
            ? `命中 ${filtered.length} / ${segments.length} 段`
            : `共 ${segments.length} 段`}
        </span>
      </div>

      {filtered.length === 0 ? (
        <EmptyState
          compact
          icon={<FileText size={24} />}
          title={segments.length ? '没有匹配的课堂原话' : '暂无课堂识别文本'}
          action={
            query ? (
              <button
                type="button"
                className="wb-btn wb-btn-secondary"
                onClick={() => setQuery('')}
              >
                清空搜索
              </button>
            ) : undefined
          }
        />
      ) : (
        <TranscriptWindow
          key={JSON.stringify([search, filtered.length, search ? null : activeSegmentId])}
          segments={filtered}
          activeSegmentId={activeSegmentId}
          onJump={onJump}
          searching={Boolean(search)}
        />
      )}
    </div>
  )
})
