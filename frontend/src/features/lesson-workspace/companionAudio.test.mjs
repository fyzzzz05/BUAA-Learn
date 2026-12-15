import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import test from 'node:test'
import {transformSync} from 'esbuild'

const source = readFileSync(new URL('./companionAudio.ts', import.meta.url), 'utf8')
const {code} = transformSync(source, {loader: 'ts', format: 'esm', target: 'es2022'})
const {bindCompanionAudio} = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)

class Media extends EventTarget {
  HAVE_FUTURE_DATA = 3
  readyState = 0
  paused = true
  currentTime = 0
  playbackRate = 1
  volume = 1
  muted = false

  emit(type, state) {
    Object.assign(this, state)
    this.dispatchEvent(new Event(type))
  }
  async play() { this.paused = false }
  pause() { this.paused = true }
  after(audio) { this.audio = audio }
  removeAttribute(name) { delete this[name] }
  load() { this.readyState = 0 }
  remove() { this.removed = true }
}

function makeTrackList(count) {
  const list = Object.assign(new EventTarget(), {length: count})
  for (let i = 0; i < count; i += 1) list[i] = {enabled: true}
  return list
}

function setup(t, count) {
  const video = new Media()
  if (count !== undefined) video.audioTracks = makeTrackList(count)
  const original = globalThis.document
  globalThis.document = {createElement: () => new Media()}
  const cleanup = bindCompanionAudio(video, 'teacher.mp4')
  t.after(() => {
    cleanup()
    if (original) globalThis.document = original
    else delete globalThis.document
  })
  assert.equal(video.audio?.src, 'teacher.mp4')
  video.emit('loadedmetadata', {readyState: 4})
  return {video, audio: video.audio, cleanup}
}

test('embedded silent PPT audio tracks are disabled while teacher companion plays', t => {
  const {video, audio} = setup(t, 1)
  assert.equal(video.audioTracks[0].enabled, false)
  assert.equal(video.muted, false)
  assert.equal(audio.src, 'teacher.mp4')
  audio.emit('loadedmetadata', {readyState: 4})
  video.emit('playing', {paused: false})
  assert.equal(audio.paused, false)
  // Late-added tracks are disabled too without stopping companion audio
  video.audioTracks[1] = {enabled: true}
  video.audioTracks.length = 2
  video.audioTracks.dispatchEvent(new Event('addtrack'))
  assert.equal(video.audioTracks[1].enabled, false)
  assert.equal(audio.paused, false)
})

test('missing audioTracks uses the companion and late metadata follows the initial seek', t => {
  const {video, audio, cleanup} = setup(t)
  video.emit('play', {currentTime: 95, paused: false})
  audio.emit('loadedmetadata', {readyState: 4})
  assert.equal(audio.currentTime, 95)
  assert.equal(audio.paused, false)
  cleanup()
  video.emit('playing')
  assert.ok(audio.paused && audio.removed && !audio.src)
})

test('buffering, scrubbing, controls, pause and end follow video events', t => {
  const {video, audio} = setup(t, 0)
  audio.emit('loadedmetadata', {readyState: 4})
  video.emit('play', {paused: false})
  video.emit('waiting')
  video.emit('seeked', {currentTime: 12})
  assert.ok(audio.paused)
  video.emit('playing')
  assert.equal(audio.paused, false)
  video.emit('seeking', {seeking: true})
  assert.ok(audio.paused)
  video.emit('seeked', {seeking: false, currentTime: 21})
  assert.equal(audio.currentTime, 21)
  assert.equal(audio.paused, false)
  video.emit('volumechange', {muted: true, volume: 0.25})
  video.emit('ratechange', {playbackRate: 1.5})
  assert.deepEqual([audio.muted, audio.volume, audio.playbackRate], [true, 0.25, 1.5])
  video.emit('pause', {paused: true})
  assert.ok(audio.paused)
  video.emit('play', {paused: false})
  video.emit('ended', {ended: true})
  assert.ok(audio.paused)
})

test('drift correction skips small offsets, active seeks and recurring decoder latency', t => {
  const {video, audio} = setup(t, 0)
  audio.emit('loadedmetadata', {readyState: 4})
  video.emit('timeupdate', {currentTime: 0.35})
  assert.equal(audio.currentTime, 0)
  video.emit('timeupdate', {currentTime: 0.4, seeking: true})
  assert.equal(audio.currentTime, 0)
  audio.seeking = true
  video.emit('timeupdate', {seeking: false})
  assert.equal(audio.currentTime, 0)
  audio.seeking = false
  video.emit('timeupdate')
  assert.equal(audio.currentTime, 0.4)
  video.emit('timeupdate', {currentTime: 0.8})
  assert.equal(audio.currentTime, 0.8 + 0.35)
  video.emit('timeupdate', {currentTime: 3})
  assert.equal(audio.currentTime, 3)
})
