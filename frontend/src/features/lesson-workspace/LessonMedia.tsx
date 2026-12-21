import {memo, type RefObject, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState} from 'react'
import type {SlideItem} from '@/app/types'
import {formatClock} from '@/shared/lib/format'
import {bindCompanionAudio} from './companionAudio'

const SLIDES_BATCH = 32

export function ReplayVideo({
  videoRef,
  src,
  companionUrl,
  subtitleTrackUrl,
  captionsEnabled = true,
  seekTime,
  playOnSeek,
  onPlaybackError,
}: {
  videoRef: RefObject<HTMLVideoElement | null>
  src: string
  companionUrl?: string
  subtitleTrackUrl: string
  captionsEnabled?: boolean
  seekTime?: number | null
  playOnSeek?: boolean
  onPlaybackError: (failed: boolean) => void
}) {
  useLayoutEffect(() => {
    const video = videoRef.current!
    const unbind = companionUrl ? bindCompanionAudio(video, companionUrl) : undefined
    return () => {
      video.pause()
      unbind?.()
    }
  }, [videoRef, src, companionUrl])

  const syncCaptions = useCallback(() => {
    const track = videoRef.current?.querySelector('track')?.track
    if (track) track.mode = captionsEnabled ? 'showing' : 'hidden'
  }, [videoRef, captionsEnabled])

  useLayoutEffect(syncCaptions, [syncCaptions, subtitleTrackUrl])

  return (
    <video
      ref={videoRef}
      src={src}
      preload="metadata"
      controls
      playsInline
      onError={() => onPlaybackError(true)}
      onLoadedMetadata={({currentTarget: video}) => {
        onPlaybackError(false)
        syncCaptions()
        if (seekTime != null) {
          video.currentTime = seekTime
          if (playOnSeek) void video.play().catch(() => {})
        }
      }}
    >
      {subtitleTrackUrl && (
        <track
          key={subtitleTrackUrl}
          kind="subtitles"
          srcLang="zh"
          label="课堂字幕"
          src={subtitleTrackUrl}
          default
          onLoad={syncCaptions}
        />
      )}
    </video>
  )
}

export const SlidesGridView = memo(function SlidesGridView({
  slides,
  onSelect,
}: {
  slides: SlideItem[]
  onSelect: (slide: {url: string; title: string}) => void
}) {
  const [visibleCount, setVisibleCount] = useState(SLIDES_BATCH)
  const sentinelRef = useRef<HTMLDivElement | null>(null)

  useEffect(() => {
    setVisibleCount(SLIDES_BATCH)
  }, [slides])

  useEffect(() => {
    const sentinel = sentinelRef.current
    if (!sentinel || visibleCount >= slides.length) return
    if (typeof IntersectionObserver === 'undefined') return
    const observer = new IntersectionObserver(
      entries => {
        if (entries.some(e => e.isIntersecting)) {
          setVisibleCount(prev => Math.min(slides.length, prev + SLIDES_BATCH))
        }
      },
      {rootMargin: '500px 0px'},
    )
    observer.observe(sentinel)
    return () => observer.disconnect()
  }, [visibleCount, slides.length])

  const visibleSlides = useMemo(() => slides.slice(0, visibleCount), [slides, visibleCount])

  return (
    <>
      <div className="wb-slides-grid">
        {visibleSlides.map((slide, idx) => {
          const url = slide.image_url || slide.url || slide.path || ''
          const stamp = slide.time ?? slide.start
          const label = stamp !== undefined ? `第 ${idx + 1} 张 · ${formatClock(stamp)}` : `第 ${idx + 1} 张`
          return (
            <button
              key={slide.id || idx}
              type="button"
              className="wb-slide-card"
              onClick={() => url && onSelect({url, title: label})}
            >
              {url && <img src={url} alt={label} loading="lazy" decoding="async" />}
              <span>{label}</span>
            </button>
          )
        })}
      </div>
      {visibleCount < slides.length && (
        <div ref={sentinelRef} className="wb-transcript-sentinel">
          <button
            type="button"
            className="wb-transcript-load-more"
            onClick={() => setVisibleCount(prev => Math.min(slides.length, prev + SLIDES_BATCH))}
          >
            加载更多截图（{visibleCount} / {slides.length}）
          </button>
        </div>
      )}
    </>
  )
})
