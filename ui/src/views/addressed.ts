// Who a message in a group chat is for (the same rule as group.rs in Mimir, so what the composer shows is who answers).

/** The bots a message addresses, in the order it names them: "Scout, …" or "Scout: …" at its start, or "@Scout" anywhere
 *  (not inside a word or an email address). A name merely used in a sentence addresses nobody. */
export function addressed(text: string, members: { id: number; name: string }[]): number[] {
  const low = text.trimStart().toLowerCase()
  const names = members.map(m => ({ id: m.id, n: m.name.trim().toLowerCase() })).filter(m => m.n).sort((a, b) => [...b.n].length - [...a.n].length)
  const ends = (rest: string) => !rest || !/[\p{L}\p{N}]/u.test([...rest][0])
  const hits: [number, number][] = []
  const lead = names.find(m => low.startsWith(m.n) && /^[,:]/.test(low.slice(m.n.length).trimStart()))
  if (lead) hits.push([0, lead.id])
  for (let i = low.indexOf('@'); i >= 0; i = low.indexOf('@', i + 1)) {
    const before = [...low.slice(0, i)].at(-1)
    if (before && /[\p{L}\p{N}.]/u.test(before)) continue
    const rest = low.slice(i + 1)
    const m = names.find(m => rest.startsWith(m.n) && ends(rest.slice(m.n.length)))
    if (m) hits.push([i, m.id])
  }
  return [...new Set(hits.sort((a, b) => a[0] - b[0]).map(h => h[1]))]
}

/** The "@frag" being typed at the end of the message, for completing a bot's name. */
export const mentionAt = (text: string) => /(?:^|\s)@([^\s@]*)$/.exec(text)?.[1] ?? null
