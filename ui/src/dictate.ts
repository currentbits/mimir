// Dictation in a browser or on a phone: the page records with the browser's own recorder (whatever format it picks),
// decodes and resamples to 16 kHz mono itself, and sends 16-bit PCM to the server, which writes out the words
// (transcribe_dictation). The browser's own speech recognition is never used: it can send audio to Google or Apple
// without saying so. Nothing here is stored: the recording lives in memory until it's written out or dropped.

/** The longest dictation (the server refuses longer), and when to warn that it's nearly up. */
export const MAX_SECS = 300
export const WARN_SECS = MAX_SECS - 60

/** Why this page can't use the microphone at all: not over https (browsers keep it from plain http), or a browser
 *  without a recorder. */
export function micBlocked(): 'https' | 'unsupported' | null {
  if (!window.isSecureContext) return 'https'
  if (!navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === 'undefined') return 'unsupported'
  return null
}

export type Recording = {
  /** Stops and gives what was said; the microphone is released. */
  stop: () => Promise<Blob>
  /** Stops, drops it, releases the microphone. */
  cancel: () => void
  /** How loud it is now, 0 to 1; -1 when the browser can't say (a pulse stands in). */
  level: () => number
}

/** Starts recording. `ended`: the microphone went away by itself (unplugged, taken by the phone for a call). */
export async function record(ended: () => void): Promise<Recording> {
  const stream = await navigator.mediaDevices.getUserMedia({ audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true } })
  let rec: MediaRecorder
  try { rec = new MediaRecorder(stream) } catch (e) { stream.getTracks().forEach(t => t.stop()); throw e }
  const parts: Blob[] = []
  rec.ondataavailable = e => { if (e.data.size) parts.push(e.data) }
  // The level meter: optional (some browsers start an AudioContext only after a tap; then it pulses instead).
  let ctx: AudioContext | null = null, meter: AnalyserNode | null = null
  try {
    ctx = new AudioContext()
    meter = ctx.createAnalyser()
    meter.fftSize = 512
    ctx.createMediaStreamSource(stream).connect(meter)
    if (ctx.state === 'suspended') void ctx.resume().catch(() => {})
  } catch { ctx = null; meter = null }
  const wave = new Uint8Array(512)
  let done = false
  const release = () => {
    if (done) return
    done = true
    stream.getTracks().forEach(t => t.stop())
    void ctx?.close().catch(() => {})
  }
  stream.getAudioTracks().forEach(t => t.addEventListener('ended', () => { if (!done) ended() }))
  // Some browsers refuse to start here (an unsupported format, a device in a bad state): the microphone is let go of.
  try { rec.start() } catch (e) { release(); throw e }
  return {
    stop: () => new Promise((resolve, reject) => {
      rec.onstop = () => { release(); resolve(new Blob(parts, { type: rec.mimeType })) }
      rec.onerror = () => { release(); reject(new Error('the recording stopped unexpectedly')) }
      if (rec.state === 'inactive') { release(); resolve(new Blob(parts, { type: rec.mimeType })) } else rec.stop()
    }),
    cancel: () => { rec.ondataavailable = null; rec.onstop = null; if (rec.state !== 'inactive') rec.stop(); release() },
    level: () => {
      if (!meter || ctx?.state !== 'running') return -1
      meter.getByteTimeDomainData(wave)
      let sum = 0
      for (const v of wave) sum += ((v - 128) / 128) ** 2
      return Math.min(1, Math.sqrt(sum / wave.length) * 4)
    },
  }
}

/** A recording → 16 kHz mono 16-bit PCM, base64 (little-endian, as every phone and computer stores it), at most
 *  MAX_SECS. `silent`: nothing loud enough to be speech in any half second, or in the last piece if that's at least
 *  0.15 s (a quick "Yes"), as the server checks; then it isn't sent. */
export async function toPcm(blob: Blob): Promise<{ pcm: string; silent: boolean }> {
  if (!blob.size) return { pcm: '', silent: true }
  const Offline = window.OfflineAudioContext ?? (window as unknown as { webkitOfflineAudioContext: typeof OfflineAudioContext }).webkitOfflineAudioContext
  const decoded = await new Offline(1, 1, 16_000).decodeAudioData(await blob.arrayBuffer())
  const n = Math.min(Math.ceil(decoded.duration * 16_000), MAX_SECS * 16_000)
  if (!n) return { pcm: '', silent: true }
  // Rendered through a one-channel context at 16 kHz: the browser mixes stereo down and resamples.
  const ctx = new Offline(1, n, 16_000)
  const src = ctx.createBufferSource()
  src.buffer = decoded
  src.connect(ctx.destination)
  src.start()
  const out = (await ctx.startRendering()).getChannelData(0)
  const pcm = new Int16Array(out.length)
  let loud = false
  for (let i = 0; i < out.length; i += 8_000) {
    let sum = 0
    const end = Math.min(out.length, i + 8_000)
    for (let j = i; j < end; j++) {
      const s = Math.max(-1, Math.min(1, out[j]))
      pcm[j] = s * 0x7fff
      sum += s * s
    }
    if (end - i >= 2_400 && Math.sqrt(sum / (end - i)) > 0.004) loud = true
  }
  return { pcm: base64(new Uint8Array(pcm.buffer)), silent: !loud }
}

function base64(bytes: Uint8Array): string {
  let s = ''
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000))
  return btoa(s)
}

/** What to do when the browser said no to the microphone, in this browser's own words. */
export function allowMic(): string {
  const ua = navigator.userAgent
  if (/iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1))
    return 'Microphone access is off for Mimir. On an iPhone or iPad: tap ᴀA in the address bar → Website Settings → Microphone → Allow (for the Home Screen app: Settings → Apps → Safari → Microphone), then try again.'
  if (/Android/.test(ua)) return 'Microphone access is off for Mimir. Tap the icon left of the address → Permissions → Microphone → Allow, then try again.'
  if (/Firefox\//.test(ua)) return 'Microphone access is off for Mimir. Click the crossed-out microphone in the address bar, clear the block, then try again.'
  if (/Safari\//.test(ua) && !/Chrome|Chromium|Edg\//.test(ua)) return 'Microphone access is off for Mimir. In Safari: Settings for This Website (in the Safari menu) → Microphone → Allow, then try again.'
  return 'Microphone access is off for Mimir. Click the icon left of the address → Microphone → Allow, then try again.'
}
