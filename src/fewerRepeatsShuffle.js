// Adaptive continuous-weighted Smart Shuffle (Efraimidis-Spirakis exponential race)
// with artist de-clumping: fixes the ~180-song "same songs every time" stuck-bucket trap
// caused by fixed rank walls (rank >= 100 / >= 20), while staying O(n log n) with zero DB writes.
export const SHUFFLE_HISTORY_LIMIT = 200

function normalizeArtist(item) {
  const raw = typeof item?.artist === 'string' ? item.artist.trim().toLowerCase() : ''
  return !raw || raw === 'unknown artist' ? '' : raw
}

function declumpArtists(list) {
  if (list.length <= 2) return list
  for (let i = 1; i < list.length; i++) {
    const prev = normalizeArtist(list[i - 1])
    if (!prev) continue
    const curr = normalizeArtist(list[i])
    if (curr !== prev) continue
    const limit = Math.min(list.length, i + 14)
    for (let j = i + 1; j < limit; j++) {
      if (normalizeArtist(list[j]) !== prev) {
        ;[list[i], list[j]] = [list[j], list[i]]
        break
      }
    }
  }
  return list
}

export function fewerRepeatsShuffle(items, recentIds = [], random = Math.random) {
  if (!Array.isArray(items) || items.length <= 1) return Array.isArray(items) ? [...items] : []

  const ranks = new Map()
  for (const id of recentIds.slice(0, SHUFFLE_HISTORY_LIMIT)) {
    const key = String(id)
    if (!ranks.has(key)) ranks.set(key, ranks.size)
  }

  // Fast pure Fisher-Yates when no recency history is active (O(n) for 10k+ queues).
  if (ranks.size === 0) {
    const out = [...items]
    for (let i = out.length - 1; i > 0; i--) {
      const j = Math.floor(random() * (i + 1))
      ;[out[i], out[j]] = [out[j], out[i]]
    }
    return declumpArtists(out)
  }

  // Keep the currently-playing / most-recently-heard song (rank === 0) at the very end,
  // while using smooth continuous weights for all other tracks so medium libraries (~180 songs)
  // mix freely across the entire catalog without getting trapped in a small fixed bucket.
  const n = items.length
  const cooldown = Math.min(SHUFFLE_HISTORY_LIMIT, Math.max(12, Math.round(n * 0.35)))
  const deferredLast = []
  const scored = []

  for (let idx = 0; idx < n; idx++) {
    const item = items[idx]
    const rank = ranks.get(String(item.id))
    if (rank === 0) {
      deferredLast.push(item)
      continue
    }
    let weight
    if (rank == null) {
      weight = 1.25
    } else if (rank >= cooldown) {
      const span = Math.max(1, SHUFFLE_HISTORY_LIMIT - cooldown)
      const tailProgress = Math.min(1, (rank - cooldown) / span)
      weight = 0.88 + 0.30 * tailProgress
    } else {
      const t = rank / cooldown
      weight = 0.04 + 0.60 * t * t
    }
    const rawU = Number(random())
    const u = Math.min(1 - 1e-9, Math.max(1e-9, Number.isFinite(rawU) ? rawU : 0.5))
    const score = -Math.log(u) / weight
    scored.push({ score, idx, item })
  }

  scored.sort((a, b) => (a.score - b.score) || (a.idx - b.idx))
  const mainList = declumpArtists(scored.map(entry => entry.item))
  for (let i = deferredLast.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1))
    ;[deferredLast[i], deferredLast[j]] = [deferredLast[j], deferredLast[i]]
  }
  return [...mainList, ...deferredLast]
}

export class ShuffleHistory {
  ids = []
  currentId = null
  get recentIds() {
    return this.currentId == null ? this.ids
      : [String(this.currentId), ...this.ids.filter(id => id !== String(this.currentId))].slice(0, SHUFFLE_HISTORY_LIMIT)
  }
  generation = 0
  async load(fetchIds) {
    const generation = ++this.generation
    this.ids = []
    try {
      const ids = await fetchIds()
      if (generation !== this.generation) return
      // Keep plays recorded while the initial history request was in flight.
      this.ids = [...new Set([...this.ids, ...ids].map(String))].slice(0, SHUFFLE_HISTORY_LIMIT)
    } catch { /* History is optional: ordinary shuffle remains available. */ }
  }
  remember(id) {
    if (id == null) return
    const key = String(id)
    this.ids = [key, ...this.ids.filter(value => value !== key)].slice(0, SHUFFLE_HISTORY_LIMIT)
  }
}

export const shuffleHistory = new ShuffleHistory()
