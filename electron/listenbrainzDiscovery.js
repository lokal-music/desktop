// ListenBrainz Discovery, Daily/Weekly playlists, collaborative-filtering
// recommendations, LB Radio, and zero-auth Deezer similar-music fallback.
// Shared by Electron IPC and the Express web server.

const LB_API = 'https://api.listenbrainz.org/1'
const DEEZER_API = 'https://api.deezer.com'
const CAA_ROOT = 'https://coverartarchive.org/release'
const REQUEST_TIMEOUT_MS = 15000
const CACHE_TTL_MS = 5 * 60 * 1000
const MAX_PLAYLISTS = 8
const CF_METADATA_BATCH = 25

const key = value => String(value || '').normalize('NFKC').trim().toLowerCase()
const songKey = track => `${key(track?.artist)}\0${key(track?.title)}`

const discoveryCaches = new WeakMap()

function unique(items, identify = songKey) {
  const seen = new Set()
  return (Array.isArray(items) ? items : []).filter(item => {
    const id = identify(item)
    if (!id || seen.has(id)) return false
    seen.add(id)
    return true
  })
}

function weave(groups) {
  const result = []
  const maxLen = Math.max(0, ...groups.map(group => group.length))
  for (let i = 0; i < maxLen; i++) {
    for (const group of groups) {
      if (group[i]) result.push(group[i])
    }
  }
  return result
}

async function mapLimited(items, callback, concurrency = 4) {
  const out = new Array(items.length)
  let index = 0
  await Promise.all(Array.from({ length: Math.min(concurrency, items.length) }, async () => {
    while (index < items.length) {
      const at = index++
      out[at] = await callback(items[at], at)
    }
  }))
  return out
}

function caaArtworkUrl(mbid) {
  const clean = String(mbid || '').trim()
  return clean ? `${CAA_ROOT}/${encodeURIComponent(clean)}/front-250` : ''
}

async function fetchJson(url, { headers = {}, timeoutMs = REQUEST_TIMEOUT_MS, fetchImpl = fetch } = {}) {
  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), timeoutMs)
  try {
    const res = await fetchImpl(url, {
      method: 'GET',
      headers: { Accept: 'application/json', 'User-Agent': 'LokalMusic/4.0', ...headers },
      signal: controller.signal,
    })
    if (res.status === 204) return { ok: true, status: 204, json: null }
    const json = await res.json().catch(() => null)
    return { ok: res.ok, status: res.status, json }
  } catch (error) {
    return { ok: false, status: 0, json: null, error: error?.name === 'AbortError' ? 'timed out' : error?.message || 'Request failed' }
  } finally {
    clearTimeout(timer)
  }
}

function extractPlaylistMbid(identifier) {
  const str = String(identifier || '').trim()
  if (!str) return ''
  const match = str.match(/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$/i)
  if (match) return match[1]
  return str.split('/').filter(Boolean).at(-1) || ''
}

function stripHtml(text) {
  return String(text || '').replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').trim()
}

function parseJspfTrack(track) {
  const ext = track?.extension?.['https://musicbrainz.org/doc/jspf#track'] || {}
  const meta = ext?.additional_metadata || track?.additional_metadata || {}
  const caaMbid = meta?.caa_release_mbid || ext?.caa_release_mbid || ''
  const title = String(track?.title || '').trim()
  const artist = String(track?.creator || '').trim()
  if (!title || !artist) return null
  const durationMs = Number(track?.duration)
  return {
    title,
    artist,
    album: String(track?.album || '').trim(),
    duration: Number.isFinite(durationMs) && durationMs > 0 ? Math.round(durationMs / 1000) : null,
    artwork_url: caaArtworkUrl(caaMbid),
    source: 'listenbrainz',
  }
}

function playlistPriority(entry) {
  const pl = entry?.playlist || entry || {}
  const ext = pl?.extension?.['https://musicbrainz.org/doc/jspf#playlist'] || {}
  const patch = String(ext?.additional_metadata?.algorithm_metadata?.source_patch || '').toLowerCase()
  const title = String(pl?.title || '').toLowerCase()
  if (patch === 'daily-jams' || /daily\s+jams/.test(title)) return 0
  if (patch === 'weekly-jams' || /weekly\s+jams/.test(title)) return 1
  if (patch === 'weekly-exploration' || /weekly\s+exploration/.test(title)) return 2
  if (patch === 'weekly-new-albums' || /new\s+albums/.test(title)) return 3
  return 10
}

function quickPicksFromListens(history, now = Date.now()) {
  const end = Math.floor(now / 1000)
  const cutoff = end - 7 * 24 * 60 * 60
  const grouped = new Map()
  for (const track of Array.isArray(history) ? history : []) {
    const scrobbledAt = Number(track?.scrobbledAt) || 0
    if (scrobbledAt <= 0 || scrobbledAt < cutoff || scrobbledAt > end || !track?.title || !track?.artist) continue
    const id = songKey(track)
    const current = grouped.get(id)
    if (current) {
      current.scrobbleCount++
      if (scrobbledAt > current.track.scrobbledAt) current.track = track
    } else {
      grouped.set(id, { track, scrobbleCount: 1 })
    }
  }
  return [...grouped.values()]
    .sort((a, b) => b.scrobbleCount - a.scrobbleCount || (b.track.scrobbledAt || 0) - (a.track.scrobbledAt || 0))
    .map(({ track, scrobbleCount }) => ({ ...track, scrobbleCount, reason: 'Listened most often · past week' }))
}

async function fetchStatsWithFallback(username, kind, headers, fetchImpl, warnings) {
  const ranges = ['month', 'quarter', 'all_time']
  for (const range of ranges) {
    const res = await fetchJson(
      `${LB_API}/stats/user/${encodeURIComponent(username)}/${kind}?range=${range}&count=30`,
      { headers, fetchImpl },
    )
    if (res.status === 204) continue
    if (!res.ok) {
      warnings.push(`stats/${kind} (${range}): ${res.error || res.json?.error || `HTTP ${res.status}`}`)
      return null
    }
    const rows = kind === 'artists' ? res.json?.payload?.artists : res.json?.payload?.releases
    if (Array.isArray(rows) && rows.length) return { range, rows }
  }
  return { range: 'all_time', rows: [] }
}

async function fetchCreatedForMixes(username, headers, fetchImpl, warnings) {
  const res = await fetchJson(
    `${LB_API}/user/${encodeURIComponent(username)}/playlists/createdfor?count=25`,
    { headers, fetchImpl },
  )
  if (!res.ok) {
    warnings.push(`playlists/createdfor: ${res.error || res.json?.error || `HTTP ${res.status}`}`)
    return null
  }
  const rawList = Array.isArray(res.json?.playlists) ? res.json.playlists : []
  if (!rawList.length) return []

  const ranked = [...rawList].sort((a, b) => playlistPriority(a) - playlistPriority(b)).slice(0, MAX_PLAYLISTS)
  const resolved = await mapLimited(ranked, async entry => {
    const summary = entry?.playlist || entry || {}
    const mbid = extractPlaylistMbid(summary.identifier)
    if (!mbid) return null
    const detail = await fetchJson(`${LB_API}/playlist/${encodeURIComponent(mbid)}`, { headers, fetchImpl })
    if (!detail.ok || !detail.json?.playlist) {
      warnings.push(`playlist/${mbid}: ${detail.error || detail.json?.error || `HTTP ${detail.status}`}`)
      return null
    }
    const pl = detail.json.playlist
    const ext = pl?.extension?.['https://musicbrainz.org/doc/jspf#playlist'] || {}
    const sourcePatch = String(ext?.additional_metadata?.algorithm_metadata?.source_patch || '').toLowerCase()
    const tracks = (Array.isArray(pl.track) ? pl.track : []).map(parseJspfTrack).filter(Boolean)
    if (!tracks.length) return null
    const imageUrl = tracks.find(t => t.artwork_url)?.artwork_url || ''
    const subtitle = stripHtml(pl.annotation) || `${tracks.length} tracks`
    return {
      id: mbid,
      title: String(pl.title || summary.title || 'ListenBrainz Playlist').trim(),
      subtitle,
      author: 'ListenBrainz',
      imageUrl,
      artwork_url: imageUrl,
      thumbnail: imageUrl,
      tracks,
      source: 'listenbrainz',
      sourcePatch,
    }
  }, 4)

  return resolved.filter(Boolean)
}

async function fetchCfRecommendations(username, headers, fetchImpl, warnings) {
  const res = await fetchJson(
    `${LB_API}/cf/recommendation/user/${encodeURIComponent(username)}/recording?count=50`,
    { headers, fetchImpl },
  )
  if (res.status === 204 || res.status === 404) return []
  if (!res.ok) {
    warnings.push(`cf/recommendation: ${res.error || res.json?.error || `HTTP ${res.status}`}`)
    return null
  }
  const mbids = (Array.isArray(res.json?.payload?.mbids) ? res.json.payload.mbids : [])
    .map(item => String(item?.recording_mbid || '').trim())
    .filter(Boolean)
  if (!mbids.length) return []

  const batches = []
  for (let i = 0; i < mbids.length; i += CF_METADATA_BATCH) {
    batches.push(mbids.slice(i, i + CF_METADATA_BATCH))
  }
  const metadataMaps = await mapLimited(batches, async batch => {
    const metaRes = await fetchJson(
      `${LB_API}/metadata/recording/?recording_mbids=${encodeURIComponent(batch.join(','))}&inc=artist+release`,
      { headers, fetchImpl },
    )
    if (!metaRes.ok || !metaRes.json || typeof metaRes.json !== 'object') {
      warnings.push(`metadata/recording: ${metaRes.error || metaRes.json?.error || `HTTP ${metaRes.status}`}`)
      return {}
    }
    return metaRes.json
  }, 3)

  const merged = Object.assign({}, ...metadataMaps)
  const tracks = []
  for (const mbid of mbids) {
    const info = merged[mbid]
    if (!info) continue
    const title = String(info?.recording?.name || '').trim()
    const artist = String(info?.artist?.name || info?.artist?.artists?.[0]?.name || '').trim()
    if (!title || !artist) continue
    const lengthMs = Number(info?.recording?.length)
    const caaMbid = info?.release?.caa_release_mbid || ''
    tracks.push({
      title,
      artist,
      album: String(info?.release?.name || '').trim(),
      duration: Number.isFinite(lengthMs) && lengthMs > 0 ? Math.round(lengthMs / 1000) : null,
      artwork_url: caaArtworkUrl(caaMbid),
      source: 'listenbrainz',
      reason: 'Recommended by ListenBrainz',
    })
  }
  return unique(tracks)
}

async function fetchRecentListens(username, headers, fetchImpl, warnings) {
  const res = await fetchJson(
    `${LB_API}/user/${encodeURIComponent(username)}/listens?count=100`,
    { headers, fetchImpl },
  )
  if (!res.ok) {
    warnings.push(`listens: ${res.error || res.json?.error || `HTTP ${res.status}`}`)
    return null
  }
  const listens = Array.isArray(res.json?.payload?.listens) ? res.json.payload.listens : []
  return listens.map(item => {
    const meta = item?.track_metadata || {}
    const info = meta?.additional_info || {}
    const title = String(meta.track_name || '').trim()
    const artist = String(meta.artist_name || '').trim()
    if (!title || !artist) return null
    const durationMs = Number(info.duration_ms)
    const durationSec = Number(info.duration)
    return {
      title,
      artist,
      album: String(meta.release_name || '').trim(),
      duration: Number.isFinite(durationMs) && durationMs > 0
        ? Math.round(durationMs / 1000)
        : (Number.isFinite(durationSec) && durationSec > 0 ? Math.round(durationSec) : null),
      artwork_url: caaArtworkUrl(info.caa_release_mbid || meta?.mbid_mapping?.caa_release_mbid),
      scrobbledAt: Number(item?.listened_at) || null,
      source: 'listenbrainz',
    }
  }).filter(Boolean)
}

/**
 * Load ListenBrainz Discovery shelves: Daily/Weekly created-for playlists,
 * collaborative-filtering recommendations, recent listens, Quick Picks,
 * top artists, and top releases.
 */
async function loadListenBrainzDiscovery({
  username,
  token = '',
  page = 0,
  force = false,
  now = Date.now(),
  fetchImpl = fetch,
} = {}) {
  const cleanUser = String(username || '').trim()
  if (!cleanUser) {
    return { error: 'Connect ListenBrainz in Integrations to load your Daily & Weekly playlists and Discovery shelves.' }
  }
  const cleanToken = String(token || '').trim()
  const pageNum = Math.min(1000, Math.max(0, Math.trunc(Number(page) || 0)))
  const headers = cleanToken ? { Authorization: `Token ${cleanToken}` } : {}

  if (!discoveryCaches.has(fetchImpl)) discoveryCaches.set(fetchImpl, new Map())
  const cache = discoveryCaches.get(fetchImpl)
  const cacheKey = `${cleanUser.toLowerCase()}\0${cleanToken ? 'auth' : 'anon'}`
  const cached = cache.get(cacheKey)
  const cacheValid = !force && cached && now >= cached.at && (now - cached.at) < CACHE_TTL_MS

  let base = cacheValid ? cached.base : null
  if (!base) {
    const warnings = []
    const [mixes, cfTracks, history, topArtistsRes, topReleasesRes] = await Promise.all([
      fetchCreatedForMixes(cleanUser, headers, fetchImpl, warnings),
      fetchCfRecommendations(cleanUser, headers, fetchImpl, warnings),
      fetchRecentListens(cleanUser, headers, fetchImpl, warnings),
      fetchStatsWithFallback(cleanUser, 'artists', headers, fetchImpl, warnings),
      fetchStatsWithFallback(cleanUser, 'releases', headers, fetchImpl, warnings),
    ])

    if (![mixes, cfTracks, history, topArtistsRes, topReleasesRes].some(value => value !== null)) {
      return { error: warnings[0] || 'ListenBrainz did not answer.' }
    }

    const artists = topArtistsRes
      ? topArtistsRes.rows.map(item => ({
          name: String(item?.artist_name || '').trim(),
          playcount: Number(item?.listen_count) || 0,
          image: '',
          source: 'listenbrainz',
          reason: topArtistsRes.range === 'month'
            ? 'Your most played artists · past month'
            : topArtistsRes.range === 'quarter'
              ? 'Your most played artists · past quarter'
              : 'Your most played artists · all time',
        })).filter(a => a.name).slice(0, 30)
      : null

    const albums = topReleasesRes
      ? topReleasesRes.rows.map(item => ({
          title: String(item?.release_name || '').trim(),
          artist: String(item?.artist_name || '').trim(),
          playcount: Number(item?.listen_count) || 0,
          artwork_url: caaArtworkUrl(item?.caa_release_mbid),
          source: 'listenbrainz',
          reason: topReleasesRes.range === 'month'
            ? 'Your most played albums · past month'
            : topReleasesRes.range === 'quarter'
              ? 'Your most played albums · past quarter'
              : 'Your most played albums · all time',
        })).filter(a => a.title && a.artist).slice(0, 30)
      : null

    const quickPicks = history ? quickPicksFromListens(history, now).slice(0, 12) : null

    // Blend CF recommendations with tracks from Weekly Exploration / Daily Jams
    // so Fresh Finds is rich even for accounts with sparse CF recs.
    const mixFallbackTracks = (mixes || [])
      .filter(m => ['weekly-exploration', 'daily-jams', 'weekly-jams'].includes(m.sourcePatch) || /exploration|daily\s+jams/i.test(m.title))
      .flatMap(m => (m.tracks || []).map(t => ({ ...t, reason: `From ${m.title}` })))
    const allMixTracks = (mixes || []).flatMap(m => m.tracks || [])
    const rawFresh = unique(weave([cfTracks || [], mixFallbackTracks, allMixTracks]))
    const heardKeys = new Set((history || []).map(songKey))
    const unheardFresh = rawFresh.filter(track => !heardKeys.has(songKey(track)))
    const freshPool = unheardFresh.length >= 10 ? unheardFresh : rawFresh
    const candidatePool = unique([...freshPool, ...allMixTracks, ...(quickPicks || [])])

    base = {
      warnings: [...new Set(warnings)],
      mixes,
      quickPicks,
      history: history ? history.slice(0, 100) : null,
      artists,
      albums,
      freshPool: (cfTracks !== null || mixes !== null) ? freshPool : null,
      candidatePool,
    }

    // Only cache when all primary calls succeeded without partial failures.
    if (mixes !== null && cfTracks !== null && history !== null && topArtistsRes !== null && topReleasesRes !== null) {
      cache.set(cacheKey, { at: now, base })
      while (cache.size > 20) cache.delete(cache.keys().next().value)
    }
  }

  const rotate = (items, step) => {
    if (!Array.isArray(items) || !items.length) return items
    const offset = (pageNum * step) % items.length
    return [...items.slice(offset), ...items.slice(0, offset)]
  }

  const rotatedFresh = base.freshPool ? rotate(base.freshPool, 10).slice(0, 30) : null
  const rotatedCandidates = rotate(base.candidatePool, 12)

  return {
    source: 'listenbrainz',
    account: cleanUser,
    fetchedAt: now,
    page: pageNum,
    warnings: base.warnings,
    mixes: base.mixes,
    quickPicks: base.quickPicks,
    history: base.history,
    artists: base.artists,
    albums: base.albums,
    freshFinds: rotatedFresh,
    candidates: rotatedCandidates,
  }
}

/**
 * ListenBrainz Radio (LB Radio) for an artist. Requires a user token.
 */
async function loadListenBrainzRadio({ artist, title = '', token = '', limit = 30, fetchImpl = fetch } = {}) {
  const cleanArtist = String(artist || '').trim()
  const cleanToken = String(token || '').trim()
  const max = Math.min(50, Math.max(1, Number(limit) || 30))
  if (!cleanArtist || !cleanToken) return { tracks: [] }

  const url = `${LB_API}/explore/lb-radio?prompt=artist:(${encodeURIComponent(cleanArtist)})&mode=easy`
  const res = await fetchJson(url, {
    headers: { Authorization: `Token ${cleanToken}` },
    fetchImpl,
  })
  if (!res.ok) return { tracks: [], error: res.error || res.json?.error || `HTTP ${res.status}` }
  const rawTracks = Array.isArray(res.json?.payload?.jspf?.playlist?.track)
    ? res.json.payload.jspf.playlist.track
    : []
  const seedKey = title ? `${key(cleanArtist)}\0${key(title)}` : ''
  const tracks = unique(rawTracks.map(parseJspfTrack).filter(Boolean))
    .filter(track => !seedKey || songKey(track) !== seedKey)
    .slice(0, max)
  return { tracks }
}

async function fetchDeezerSimilar({ artist, title = '', limit = 30, fetchImpl = fetch } = {}) {
  const cleanArtist = String(artist || '').trim()
  if (!cleanArtist) return { tracks: [], artists: [] }
  const searchRes = await fetchJson(
    `${DEEZER_API}/search/artist?q=${encodeURIComponent(cleanArtist)}&limit=5`,
    { fetchImpl, timeoutMs: 10000 },
  )
  const artistRows = Array.isArray(searchRes.json?.data) ? searchRes.json.data : []
  if (!artistRows.length) return { tracks: [], artists: [] }

  const wanted = key(cleanArtist)
  const matched = artistRows.find(row => key(row?.name) === wanted) || artistRows[0]
  if (!matched?.id) return { tracks: [], artists: [] }

  const relRes = await fetchJson(
    `${DEEZER_API}/artist/${encodeURIComponent(matched.id)}/related?limit=12`,
    { fetchImpl, timeoutMs: 10000 },
  )
  const relatedRaw = Array.isArray(relRes.json?.data) ? relRes.json.data : []
  const artists = relatedRaw
    .map(a => ({
      id: a?.id,
      name: String(a?.name || '').trim(),
      image: String(a?.picture_medium || a?.picture_big || a?.picture || '').trim(),
      source: 'deezer',
    }))
    .filter(a => a.name)

  const topBatches = await mapLimited(artists.slice(0, 6), async rel => {
    if (!rel.id) return []
    const topRes = await fetchJson(
      `${DEEZER_API}/artist/${encodeURIComponent(rel.id)}/top?limit=5`,
      { fetchImpl, timeoutMs: 10000 },
    )
    const rows = Array.isArray(topRes.json?.data) ? topRes.json.data : []
    return rows.map(row => ({
      title: String(row?.title || '').trim(),
      artist: String(row?.artist?.name || rel.name).trim(),
      album: String(row?.album?.title || '').trim(),
      artwork_url: String(row?.album?.cover_medium || row?.album?.cover_big || '').trim(),
      duration: Number(row?.duration) > 0 ? Math.round(Number(row.duration)) : null,
      source: 'deezer',
    })).filter(t => t.title && t.artist)
  }, 3)

  const seedKey = title ? `${wanted}\0${key(title)}` : ''
  const tracks = unique(weave(topBatches))
    .filter(track => !seedKey || songKey(track) !== seedKey)
    .slice(0, limit)

  return {
    tracks,
    artists: artists.map(({ name, image, source }) => ({ name, image, source })),
  }
}

/**
 * Free similar music combining ListenBrainz Radio (when token is set) and
 * zero-auth Deezer related artists + top tracks. Works for every user without
 * Last.fm or ListenBrainz credentials.
 */
async function loadFreeSimilarMusic({
  artist,
  title = '',
  mode = 'track',
  token = '',
  limit = 30,
  fetchImpl = fetch,
} = {}) {
  const cleanArtist = String(artist || '').trim()
  const max = Math.min(50, Math.max(1, Number(limit) || 30))
  if (!cleanArtist) return { tracks: [], artists: [] }

  const [lbRes, deezerRes] = await Promise.all([
    token ? loadListenBrainzRadio({ artist: cleanArtist, title, token, limit: max, fetchImpl }).catch(() => ({ tracks: [] })) : Promise.resolve({ tracks: [] }),
    fetchDeezerSimilar({ artist: cleanArtist, title: mode === 'track' ? title : '', limit: max, fetchImpl }).catch(() => ({ tracks: [], artists: [] })),
  ])

  const seedKey = mode === 'track' && title ? `${key(cleanArtist)}\0${key(title)}` : ''
  const tracks = unique(weave([lbRes?.tracks || [], deezerRes?.tracks || []]))
    .filter(track => !seedKey || songKey(track) !== seedKey)
    .slice(0, max)

  const artists = unique(deezerRes?.artists || [], item => key(item.name))
  return { tracks, artists }
}

module.exports = {
  loadListenBrainzDiscovery,
  loadListenBrainzRadio,
  loadFreeSimilarMusic,
  quickPicksFromListens,
}
