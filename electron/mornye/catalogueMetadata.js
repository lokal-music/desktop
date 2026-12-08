// Bounded public catalogue metadata backfill for addons (notably Amazon Music)
// whose search or track endpoints omit album names, release dates, track/disc
// numbers, or genres. Never invents fields: requires a strict normalized
// title + lead-artist match (and duration check when both sides report one).

const CACHE_LIMIT = 400
const CACHE_TTL_MS = 30 * 60 * 1000
const cache = new Map()

function normalizeText(value) {
  return String(value || '')
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/\([^)]*\)|\[[^\]]*\]/g, ' ')
    .replace(/\b(?:feat\.?|ft\.?|featuring)\b.*$/i, '')
    .replace(/['’`]/g, '')
    .replace(/[^\p{L}\p{N}]+/gu, ' ')
    .trim()
}

function leadArtist(value) {
  const text = Array.isArray(value)
    ? value.map(a => (typeof a === 'string' ? a : a?.name || '')).filter(Boolean).join(', ')
    : String(value || '')
  return text.split(/\s*(?:,|&|;|\/|\b(?:feat\.?|ft\.?|featuring|with|x)\b)\s*/i)[0].trim()
}

function titlesMatch(a, b) {
  const x = normalizeText(a)
  const y = normalizeText(b)
  if (!x || !y) return false
  return x === y
}

function artistsMatch(a, b) {
  const x = normalizeText(leadArtist(a))
  const y = normalizeText(leadArtist(b))
  if (!x || !y) return false
  return x === y || x.includes(y) || y.includes(x)
}

function durationCompatible(aMs, bMs) {
  const a = Number(aMs) || 0
  const b = Number(bMs) || 0
  if (a <= 0 || b <= 0) return true
  return Math.abs(a - b) <= 15000
}

function bestItunesMatch(results, { title, artist, durationMs = 0 }) {
  if (!Array.isArray(results) || !results.length) return null
  let best = null
  let bestScore = -1
  for (const row of results) {
    if (!row || row.wrapperType !== 'track') continue
    if (!titlesMatch(row.trackName, title)) continue
    if (!artistsMatch(row.artistName, artist)) continue
    if (!durationCompatible(row.trackTimeMillis, durationMs)) continue
    let score = 10
    if (row.collectionName && !/\b(?:single|karaoke|tribute)\b/i.test(row.collectionName)) score += 3
    if (row.releaseDate) score += 1
    if (Number(row.trackNumber) > 0) score += 1
    if (row.primaryGenreName) score += 1
    if (score > bestScore) {
      bestScore = score
      best = row
    }
  }
  return best
}

function metadataFromItunesRow(row) {
  if (!row) return null
  const out = {}
  const album = typeof row.collectionName === 'string' ? row.collectionName.trim() : ''
  if (album) {
    out.album = album
    out.album_name = album
  }
  const albumArtist = typeof row.collectionArtistName === 'string' && row.collectionArtistName.trim()
    ? row.collectionArtistName.trim()
    : (typeof row.artistName === 'string' ? row.artistName.trim() : '')
  if (albumArtist) out.album_artist = albumArtist
  const releaseDate = typeof row.releaseDate === 'string' ? row.releaseDate.slice(0, 10) : ''
  if (/^\d{4}-\d{2}-\d{2}$/.test(releaseDate)) {
    out.release_date = releaseDate
    out.year = Number(releaseDate.slice(0, 4))
  }
  if (Number(row.trackNumber) > 0) out.track_number = Number(row.trackNumber)
  if (Number(row.discNumber) > 0) out.disc_number = Number(row.discNumber)
  if (Number(row.trackCount) > 0) out.total_tracks = Number(row.trackCount)
  const genre = typeof row.primaryGenreName === 'string' ? row.primaryGenreName.trim() : ''
  if (genre) out.genre = genre
  return Object.keys(out).length ? out : null
}

async function lookupTrackMetadata({ title, artist, durationMs = 0 }, { fetchImpl = globalThis.fetch, signal, timeoutMs = 3500 } = {}) {
  const cleanTitle = String(title || '').trim()
  const cleanArtist = leadArtist(artist)
  if (!cleanTitle || !cleanArtist || typeof fetchImpl !== 'function') return null

  const cacheKey = `${normalizeText(cleanArtist)}|${normalizeText(cleanTitle)}`
  const cached = cache.get(cacheKey)
  if (cached && Date.now() - cached.at < CACHE_TTL_MS) return cached.value

  const controller = new AbortController()
  const onAbort = () => controller.abort()
  signal?.addEventListener?.('abort', onAbort, { once: true })
  const timer = setTimeout(() => controller.abort(), timeoutMs)
  try {
    const term = `${cleanArtist} ${cleanTitle}`.slice(0, 200)
    const url = `https://itunes.apple.com/search?${new URLSearchParams({ term, entity: 'song', limit: '8' })}`
    const res = await fetchImpl(url, { signal: controller.signal })
    if (!res?.ok) return null
    const json = await res.json()
    const match = bestItunesMatch(json?.results, { title: cleanTitle, artist: cleanArtist, durationMs })
    const value = metadataFromItunesRow(match)
    cache.set(cacheKey, { at: Date.now(), value })
    if (cache.size > CACHE_LIMIT) cache.delete(cache.keys().next().value)
    return value
  } catch {
    return null
  } finally {
    clearTimeout(timer)
    signal?.removeEventListener?.('abort', onAbort)
  }
}

async function enrichMissingSearchMetadata(tracks, {
  needsEnrichment,
  merge,
  fetchImpl = globalThis.fetch,
  maxLookups = 6,
  budgetMs = 2500,
} = {}) {
  if (!Array.isArray(tracks) || !tracks.length) return tracks
  const deadline = Date.now() + budgetMs
  const pending = []
  const seen = new Set()
  for (let i = 0; i < tracks.length && pending.length < maxLookups; i++) {
    const t = tracks[i]
    if (!t || (needsEnrichment && !needsEnrichment(t))) continue
    const title = t.name || t.title || ''
    const artist = leadArtist(t.artists || t.artist || '')
    if (!title || !artist) continue
    const key = `${normalizeText(artist)}|${normalizeText(title)}`
    if (seen.has(key)) continue
    seen.add(key)
    pending.push({ index: i, key, title, artist, durationMs: Number(t.duration_ms ?? t.durationMs) || 0 })
  }
  if (!pending.length) return tracks

  const resolved = new Map()
  await Promise.all(pending.map(async item => {
    const remaining = deadline - Date.now()
    if (remaining <= 150) return
    const meta = await lookupTrackMetadata(item, { fetchImpl, timeoutMs: remaining })
    if (meta) resolved.set(item.key, meta)
  }))
  if (!resolved.size) return tracks

  return tracks.map(t => {
    if (!t) return t
    const title = t.name || t.title || ''
    const artist = leadArtist(t.artists || t.artist || '')
    const key = `${normalizeText(artist)}|${normalizeText(title)}`
    const meta = resolved.get(key)
    if (!meta) return t
    return merge ? merge(t, meta) : { ...meta, ...t }
  })
}

module.exports = {
  lookupTrackMetadata,
  enrichMissingSearchMetadata,
  bestItunesMatch,
  metadataFromItunesRow,
  normalizeText,
  leadArtist,
}
