// Read aloud: a bot's reply in a voice on this device. Only voices the browser marks `localService`: the others send
// the text to Google, Apple or Microsoft to be spoken. One reply at a time in the whole app; reading stops on a second
// tap, on leaving the chat, on a new recording and on signing out.
import { useEffect, useState, useSyncExternalStore } from 'react'
import { blocks, splitSent } from './markdown'

const synth = (): SpeechSynthesis | null => ('speechSynthesis' in window ? window.speechSynthesis : null)
const localVoices = () => synth()?.getVoices().filter(v => v.localService) ?? []

let now: string | null = null
let turn = 0
const subs = new Set<() => void>()
const set = (key: string | null) => { now = key; subs.forEach(f => f()) }

/** Which reply is being read, if any. */
export const useSpeaking = () => useSyncExternalStore(f => { subs.add(f); return () => { subs.delete(f) } }, () => now)

export function stopSpeaking() {
  if (now === null) return
  turn++
  synth()?.cancel()
  set(null)
}
// Signing out reloads the page (or a stale token sends this): nothing goes on reading after.
window.addEventListener('pagehide', stopSpeaking)
window.addEventListener('mimir-unauthorized', stopSpeaking)

/** Whether there's an on-device voice. Some browsers list their voices late, with or without `voiceschanged`. */
export function useCanSpeak(): boolean {
  const [can, setCan] = useState(() => localVoices().length > 0)
  useEffect(() => {
    const s = synth()
    if (!s) return
    const check = () => setCan(localVoices().length > 0)
    s.addEventListener('voiceschanged', check)
    const late = [250, 1000, 3000].map(ms => setTimeout(check, ms))
    return () => { s.removeEventListener('voiceschanged', check); late.forEach(clearTimeout) }
  }, [])
  return can
}

/** Read `markdown` aloud as `key`, or stop if that's what's being read. Call it from the tap itself: browsers speak
 *  only after one. */
export function speak(key: string, markdown: string) {
  const s = synth()
  if (!s) return
  if (now === key) return stopSpeaking()
  stopSpeaking()
  const pieces = speakable(markdown)
  const voice = pickVoice(localVoices(), guessLang(pieces.join(' ')), navigator.languages ?? [navigator.language])
  if (!voice || !pieces.length) return
  const mine = ++turn
  set(key)
  // All queued at once (later ones don't need a tap of their own), each short: long ones get cut off in some voices.
  pieces.forEach((text, i) => {
    const u = new SpeechSynthesisUtterance(text)
    u.voice = voice
    u.lang = voice.lang
    if (i === pieces.length - 1) u.onend = u.onerror = () => { if (turn === mine) set(null) }
    s.speak(u)
  })
}

/** A voice for `lang` (its region as the person's own if there's one), else for the person's language, else the
 *  device's default; only from `voices`, which are on-device. */
export function pickVoice(voices: SpeechSynthesisVoice[], lang: string | null, mine: readonly string[]): SpeechSynthesisVoice | null {
  const of = (l: string) => voices.filter(v => v.lang.toLowerCase().replace('_', '-').startsWith(l.toLowerCase().split('-')[0]))
  for (const l of [lang, ...mine].filter((l): l is string => !!l)) {
    const fit = of(l)
    const region = mine.find(m => m.toLowerCase().startsWith(l.toLowerCase().split('-')[0]))
    const best = fit.find(v => region && v.lang.toLowerCase().replace('_', '-') === region.toLowerCase()) ?? fit.find(v => v.default) ?? fit[0]
    if (best) return best
  }
  return voices.find(v => v.default) ?? voices[0] ?? null
}

// A few of each language's commonest words: enough to tell a reply's language when it's clear, nothing more.
const WORDS: Record<string, string[]> = {
  en: ['the', 'and', 'is', 'you', 'to', 'of', 'that', 'it', 'for', 'with', 'this', 'your', 'are', 'have'],
  nl: ['de', 'het', 'een', 'en', 'je', 'van', 'dat', 'niet', 'voor', 'met', 'ik', 'wat', 'ook', 'zijn', 'jij', 'naar'],
  de: ['der', 'die', 'das', 'und', 'ist', 'nicht', 'ich', 'mit', 'sie', 'ein', 'auf', 'für', 'du', 'zu', 'wir'],
  fr: ['le', 'la', 'les', 'et', 'est', 'vous', 'des', 'une', 'pas', 'que', 'pour', 'dans', 'je', 'tu', 'avec'],
  es: ['el', 'la', 'los', 'y', 'es', 'que', 'de', 'no', 'una', 'para', 'por', 'con', 'las', 'tu', 'yo'],
}

/** The reply's language when its words say so clearly (at least 3 of a language's common words, half again as many
 *  as any other's), else null: then the person's own language is used. */
export function guessLang(text: string): string | null {
  const words = text.toLowerCase().match(/\p{L}+/gu) ?? []
  const score = Object.entries(WORDS).map(([l, list]) => [l, words.filter(w => list.includes(w)).length] as const).sort((a, b) => b[1] - a[1])
  return score[0][1] >= 3 && score[0][1] >= score[1][1] * 1.5 ? score[0][0] : null
}

const EMOJI = /(?:\p{Regional_Indicator}{2}|\p{Extended_Pictographic}(?:\uFE0F|\p{Emoji_Modifier})*(?:\u200D\p{Extended_Pictographic}(?:\uFE0F|\p{Emoji_Modifier})*)*)/gu

/** A reply as short pieces to speak: what it shows, without its marks. Links read as their text, code blocks and
 *  tables are named, not spelled out; a run of emoji reads as one, and one that only starts a line isn't read. */
export function speakable(markdown: string): string[] {
  const text = splitSent(markdown)[0]
  const lines: string[] = []
  const say = (s: string) => { const t = plain(s); if (t) lines.push(/[.!?…:;]$/.test(t) ? t : t + '.') }
  for (const b of blocks(text)) {
    if (b.kind === 'code') lines.push('A code block.')
    else if (b.kind === 'table' && b.chart) lines.push(`A chart${b.chart.title ? ': ' + b.chart.title : ''}.`)
    else if (b.kind === 'table') { const n = Math.max(0, b.rows.length - 1); lines.push(n === 1 ? 'A table with one row.' : `A table with ${n} rows.`) }
    else if ('items' in b) b.items.forEach(it => { const box = it.text.match(/^\[([ xX])\]\s+(.*)$/s); say(box ? `${box[1] === ' ' ? 'To do' : 'Done'}: ${box[2]}` : it.text) })
    else say(b.text)
  }
  // An answer that is only an emoji or two ("👍") is read as it is.
  if (!lines.length && text.match(EMOJI)) return [text.trim()]
  return lines.flatMap(chunks)
}

/** One block's inline marks off: **bold**, _italic_, `code`, [text](link) → text, a bare link → its site. */
function plain(s: string): string {
  return s
    .replace(/`([^`\n]+)`/g, '$1')
    .replace(/\[([^\]\n]+)\]\(https?:\/\/[^\s)]+\)/g, '$1')
    .replace(/https?:\/\/[^\s<>]*[^\s<>.,;:!?)\]'"]/g, u => { try { return `a link to ${new URL(u).hostname.replace(/^www\./, '')}` } catch { return 'a link' } })
    .replace(/\*\*([^*\n]+)\*\*/g, '$1')
    .replace(/(?<![\w*])\*([^*\s][^*\n]*)\*/g, '$1')
    .replace(/(?<![\w])_([^_\s][^_\n]*)_(?![\w])/g, '$1')
    .replace(new RegExp(`^\\s*(?:${EMOJI.source}\\s*)+`, 'u'), '')
    .replace(new RegExp(`(${EMOJI.source})(?:\\s*${EMOJI.source})+`, 'gu'), '$1')
    .replace(/\s+/g, ' ')
    .trim()
}

/** Sentences, joined up to about 200 characters a piece; a longer sentence splits at a comma or a space. */
function chunks(line: string): string[] {
  const out: string[] = []
  let cur = ''
  for (let s of line.split(/(?<=[.!?…])\s+/)) {
    while (s.length > 220) {
      const cut = Math.max(s.lastIndexOf(', ', 200), s.lastIndexOf(' ', 200))
      const at = cut > 40 ? cut + 1 : 200
      out.push(...(cur ? [cur] : []), s.slice(0, at).trim())
      cur = ''
      s = s.slice(at).trim()
    }
    if (cur && cur.length + s.length + 1 > 200) { out.push(cur); cur = s } else cur = cur ? `${cur} ${s}` : s
  }
  if (cur) out.push(cur)
  return out
}
