// Safari exposes audioTracks after loadedmetadata. Other engines may omit it.
type VideoWithTracks = HTMLVideoElement & {audioTracks?: EventTarget & {length: number}}

export function bindCompanionAudio(video: VideoWithTracks, url: string) {
  const controller = new AbortController()
  const options = {signal: controller.signal}
  let audio: HTMLAudioElement | null = null
  let waiting = false
  let correctedAt = -Infinity

  function release() {
    if (!audio) return
    audio.pause()
    audio.removeAttribute('src')
    audio.load()
    audio.remove()
    audio = null
  }

  function syncSettings() {
    if (!audio) return
    audio.playbackRate = video.playbackRate
    audio.volume = video.volume
    audio.muted = video.muted
  }

  function align() {
    if (!audio?.readyState || video.seeking) return
    correctedAt = -Infinity
    // Even a seek to the current position can restart the audio decoder in WebKit.
    if (Math.abs(audio.currentTime - video.currentTime) > 0.01) {
      audio.currentTime = video.currentTime
    }
    const canPlay = !video.paused && !video.ended && !waiting && video.readyState >= video.HAVE_FUTURE_DATA
    if (canPlay && audio.paused) {
      void audio.play().catch(() => {})
    }
  }

  function checkTracks() {
    if (!video.readyState || video.audioTracks?.length) {
      release()
      return
    }
    if (audio) return
    audio = document.createElement('audio')
    audio.hidden = true
    audio.preload = 'auto'
    audio.addEventListener('loadedmetadata', align, {once: true, ...options})
    syncSettings()
    audio.src = url
    video.after(audio)
  }

  video.addEventListener('loadedmetadata', checkTracks, options)
  video.audioTracks?.addEventListener('addtrack', checkTracks, options)
  video.audioTracks?.addEventListener('removetrack', checkTracks, options)
  video.addEventListener('play', align, options)
  for (const event of ['pause', 'ended', 'seeking', 'error']) {
    video.addEventListener(event, () => audio?.pause(), options)
  }
  video.addEventListener('seeked', align, options)
  video.addEventListener('ratechange', syncSettings, options)
  video.addEventListener('volumechange', syncSettings, options)
  video.addEventListener('waiting', () => {
    waiting = true
    audio?.pause()
  }, options)
  video.addEventListener('playing', () => {
    waiting = false
    align()
  }, options)
  video.addEventListener('timeupdate', () => {
    if (!audio?.readyState || audio.seeking || video.seeking) return
    const drift = video.currentTime - audio.currentTime
    if (Math.abs(drift) <= 0.35) return
    const now = performance.now()
    // WKWebView can reintroduce a fixed output delay after each seek. If
    // direct alignment just failed, compensate once instead of seeking in a loop.
    if (video.audioTracks && drift > 0 && drift < 1 && now - correctedAt < 1500) {
      audio.currentTime = video.currentTime + 0.35
      correctedAt = -Infinity
    } else {
      audio.currentTime = video.currentTime
      correctedAt = now
    }
  }, options)
  checkTracks()

  return () => {
    controller.abort()
    release()
  }
}
