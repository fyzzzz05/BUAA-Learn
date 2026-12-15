// BUAA PPT screen-capture MP4s often embed a silent dummy AAC track (audioTracks.length === 1),
// while the classroom microphone lives on the teacher stream. Disable any embedded PPT audio
// track via AudioTrack.enabled = false (without muting the player UI) and always sync the
// companion teacher <audio>.
type AudioTrackItem = {enabled: boolean}
type AudioTrackListLike = EventTarget & ArrayLike<AudioTrackItem>
type VideoWithTracks = HTMLVideoElement & {audioTracks?: AudioTrackListLike}

export function bindCompanionAudio(video: VideoWithTracks, url: string) {
  const controller = new AbortController()
  const options = {signal: controller.signal}
  let audio: HTMLAudioElement | null = null
  let waiting = false
  let correctedAt = -Infinity

  function disableEmbeddedTracks() {
    const tracks = video.audioTracks
    if (!tracks) return
    for (let i = 0; i < tracks.length; i += 1) {
      if (tracks[i].enabled) tracks[i].enabled = false
    }
  }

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
    } else if (!canPlay && !audio.paused) {
      audio.pause()
    }
  }

  function mountCompanion() {
    disableEmbeddedTracks()
    if (audio) return
    audio = document.createElement('audio')
    audio.hidden = true
    audio.preload = 'auto'
    audio.addEventListener('loadedmetadata', align, {once: true, ...options})
    audio.addEventListener('canplay', align, {once: true, ...options})
    syncSettings()
    audio.src = url
    video.after(audio)
  }

  video.addEventListener('loadedmetadata', disableEmbeddedTracks, options)
  video.audioTracks?.addEventListener('addtrack', disableEmbeddedTracks, options)
  video.addEventListener('play', () => {
    disableEmbeddedTracks()
    if (!audio) return
    if (!audio.readyState) {
      // Unlock WebKit audio playback inside the user gesture before metadata finishes loading.
      void audio
        .play()
        .then(() => {
          if (video.paused || video.ended || waiting || video.readyState < video.HAVE_FUTURE_DATA) {
            audio?.pause()
          }
        })
        .catch(() => {})
      return
    }
    align()
  }, options)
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
  mountCompanion()

  return () => {
    controller.abort()
    release()
  }
}
