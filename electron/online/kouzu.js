'use strict'

// Dedicated native Kouzu (Muzo Data) lossless FLAC provider.
// API reference: https://data.kouzu.in/
// Kouzu resolves untouched lossless FLAC (and 320 kbps M4A fallback) streams
// from a standard 11-character YouTube / YouTube Music video ID.
// Search uses Lokal's free YouTube Music catalogue lookup (0 Kouzu credits),
// falling back to Kouzu's /api/v1/ytm/search only when needed.

const crypto = require('node:crypto')
const http = require('node:http')
const yt = require('./youtube')

const BASE = 'https://data.kouzu.in'
const API_HOST = 'data.kouzu.in'
const TRACK_ID = /^[\w-]{11}$/
const STREAM_DEFAULT_TTL_MS = 15 * 60 * 1000
const STREAM_MAX_TTL_MS = 3 * 60 * 60 * 1000
const REQUEST_TIMEOUT_MS = 12000
const PROBE_TIMEOUT_MS = 4000

const KEY_REQUIRED_MESSAGE =
  'Kouzu (Muzo Data) requires a free API key. Connect your account or paste your key in Settings → Addons.'
const INVALID_KEY_MESSAGE =
  'Your Kouzu API key was rejected. Reconnect or update your key in Settings → Addons.'
const QUOTA_EXCEEDED_MESSAGE =
  'Your Kouzu daily credit limit has been reached (resets at 00:00 UTC).'
const NOT_CACHED_MESSAGE =
  'This track is not yet in Kouzu’s lossless cache and has been queued for ingestion. Try again shortly.'

const streamCache = new Map() // `${id}:${quality}` -> stream entry
const resolving = new Map() // `${id}:${quality}` -> Promise
let activeOAuthCancel = null

function normalizeApiKey(raw) {
  const value = String(raw || '').trim().replace(/^Bearer\s+/i, '').trim()
  if (!value || value.length > 512 || /[\r\n\s]/.test(value)) return ''
  return value
}

function trackUrl(id) {
  if (!TRACK_ID.test(String(id || ''))) throw new Error('Invalid Kouzu track ID')
  return `${BASE}/api/v1/stream/lossless?id=${id}`
}

function idFromUrl(value) {
  try {
    const url = new URL(String(value || ''))
    if (url.protocol !== 'https:' || url.username || url.password) return null
    if (url.hostname === API_HOST) {
      if (/^\/api\/v1\/stream(?:\/lossless|\/aac|\/play)?\/?$/i.test(url.pathname)) {
        const id = url.searchParams.get('id') || url.searchParams.get('videoId') || ''
        return TRACK_ID.test(id) ? id : null
      }
      const match = url.pathname.match(/^\/track\/([\w-]{11})\/?$/)
      return match ? match[1] : null
    }
    const cdnMatch = url.pathname.match(/^\/muzo\/c(?:dn|nd)\/(?:flac\/lossless|m4a\/stream)\/([\w-]{11})(?:\.(?:flac|m4a))?\/?$/i)
    return cdnMatch ? cdnMatch[1] : null
  } catch {
    return null
  }
}

function safeHttpsUrl(value) {
  try {
    const url = new URL(String(value || ''))
    if (url.protocol !== 'https:' || url.username || url.password || !url.hostname) return null
    return url.href
  } catch {
    return null
  }
}

function expiryOfUrl(href) {
  try {
    const exp = Number(new URL(href).searchParams.get('exp'))
    if (Number.isFinite(exp) && exp > 1e9) {
      const ms = exp * 1000 - 90 * 1000
      const now = Date.now()
      if (ms > now + 30 * 1000) return Math.min(ms, now + STREAM_MAX_TTL_MS)
    }
  } catch {}
  return Date.now() + STREAM_DEFAULT_TTL_MS
}

/**
 * Parse a FLAC STREAMINFO metadata block from the start of a FLAC file/stream.
 * Returns { sampleRate, bitDepth, channels } or null if not valid FLAC.
 */
function parseFlacStreamInfo(buffer) {
  if (!buffer || buffer.length < 26) return null
  const u = buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer)
  if (u[0] !== 0x66 || u[1] !== 0x4c || u[2] !== 0x61 || u[3] !== 0x43) return null // 'fLaC'
  const blockType = u[4] & 0x7f
  if (blockType !== 0) return null // STREAMINFO must be first metadata block
  const blockLen = (u[5] << 16) | (u[6] << 8) | u[7]
  if (blockLen < 34 || u.length < 26) return null
  // Bytes 8..25 hold min/max block size (4), min/max frame size (6), then 8 bytes of stream info:
  // offset 18..20: 20-bit sample rate, 3-bit (channels - 1), 5-bit (bitsPerSample - 1)
  const sampleRate = (u[18] << 12) | (u[19] << 4) | ((u[20] & 0xf0) >>> 4)
  const channels = ((u[20] & 0x0e) >>> 1) + 1
  const bitDepth = (((u[20] & 0x01) << 4) | ((u[21] & 0xf0) >>> 4)) + 1
  if (sampleRate < 8000 || sampleRate > 768000) return null
  if (bitDepth < 8 || bitDepth > 64) return null
  if (channels < 1 || channels > 8) return null
  return { sampleRate, bitDepth, channels }
}

/** Best-effort, free catalog ingest call (no API key, no rate limit). */
async function queueCatalog(ids, { fetchImpl = fetch } = {}) {
  const valid = [...new Set((Array.isArray(ids) ? ids : [ids]).map(v => String(v || '')).filter(v => TRACK_ID.test(v)))].slice(0, 50)
  if (!valid.length) return null
  try {
    const controller = new AbortController()
    const timer = setTimeout(() => controller.abort(), 5000)
    try {
      const res = await fetchImpl(`${BASE}/api/v1/stream/add?id=${encodeURIComponent(valid.join(','))}`, {
        headers: { Accept: 'application/json' },
        signal: controller.signal,
      })
      if (!res?.ok) return null
      return await res.json().catch(() => null)
    } finally {
      clearTimeout(timer)
    }
  } catch {
    return null
  }
}

function mapYouTubeResult(r) {
  const id = String(r?.videoId || r?.id || '')
  if (!TRACK_ID.test(id)) return null
  const artists = Array.isArray(r.artists)
    ? r.artists.map(a => (typeof a === 'string' ? a : a?.name)).filter(Boolean)
    : []
  const artist = String(r.artist || artists.join(', ') || 'Unknown Artist')
  let thumbnail = safeHttpsUrl(r.thumbnail)
  if (!thumbnail && Array.isArray(r.thumbnails) && r.thumbnails.length) {
    const sorted = [...r.thumbnails].sort((a, b) => (Number(b?.width) || 0) - (Number(a?.width) || 0))
    thumbnail = sorted.map(t => safeHttpsUrl(t?.url)).find(Boolean) || null
  }
  const duration = Number(r.duration ?? r.durationSeconds)
  return {
    provider: 'kouzu',
    id,
    title: String(r.title || 'Unknown Track').slice(0, 500),
    artist: artist.slice(0, 500),
    artists: artists.length ? artists : [artist].filter(Boolean),
    album: typeof r.album === 'string' ? r.album.slice(0, 500) : (typeof r.album?.name === 'string' ? r.album.name.slice(0, 500) : null),
    albumId: typeof r.albumId === 'string' ? r.albumId : (typeof r.album?.id === 'string' ? r.album.id : null),
    duration: Number.isFinite(duration) && duration > 0 ? Math.round(duration) : null,
    thumbnail,
    url: trackUrl(id),
    kind: 'song',
    // Kouzu serves untouched FLAC; bit depth and sample rate remain unknown
    // until measured from the actual FLAC STREAMINFO header during playback.
    format: 'FLAC',
    quality: 'LOSSLESS',
  }
}

async function searchViaKouzuApi(query, { limit = 20, apiKey, fetchImpl = fetch, signal } = {}) {
  const key = normalizeApiKey(apiKey)
  if (!key) throw new Error(KEY_REQUIRED_MESSAGE)
  const count = Math.max(1, Math.min(50, Number.isFinite(limit) ? Math.floor(limit) : 20))
  const url = new URL(`${BASE}/api/v1/ytm/search`)
  url.searchParams.set('q', query)
  url.searchParams.set('filter', 'songs')
  url.searchParams.set('limit', String(count))
  const controller = new AbortController()
  const onAbort = () => controller.abort()
  if (signal?.aborted) controller.abort()
  else signal?.addEventListener?.('abort', onAbort, { once: true })
  const timer = setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS)
  try {
    const res = await fetchImpl(url.href, {
      headers: { Accept: 'application/json', 'X-API-Key': key, Authorization: `Bearer ${key}` },
      signal: controller.signal,
    })
    if (res.status === 401) throw new Error(INVALID_KEY_MESSAGE)
    if (res.status === 429) throw new Error(QUOTA_EXCEEDED_MESSAGE)
    if (!res.ok) throw new Error(`Kouzu search returned HTTP ${res.status}`)
    const payload = await res.json()
    const items = Array.isArray(payload?.items) ? payload.items : []
    const seen = new Set()
    return items.slice(0, count).map(mapYouTubeResult).filter(t => t && !seen.has(t.id) && seen.add(t.id))
  } finally {
    clearTimeout(timer)
    signal?.removeEventListener?.('abort', onAbort)
  }
}

async function searchTracks(query, { limit = 20, fetchImpl = fetch, apiKey = '', signal, ytSearch = yt.searchSongs, queueIngest = true } = {}) {
  const q = String(query || '').trim()
  if (!q) return []
  if (q.length > 200) throw new Error('Search is limited to 200 characters.')
  const count = Math.max(1, Math.min(50, Number.isFinite(limit) ? Math.floor(limit) : 20))
  let results = []
  try {
    const raw = await ytSearch(q, { limit: count, fetchImpl })
    const seen = new Set()
    results = (Array.isArray(raw) ? raw : []).slice(0, count).map(mapYouTubeResult).filter(t => t && !seen.has(t.id) && seen.add(t.id))
  } catch (err) {
    if (!normalizeApiKey(apiKey)) throw err
    results = await searchViaKouzuApi(q, { limit: count, apiKey, fetchImpl, signal })
  }
  if (queueIngest && results.length) {
    queueCatalog(results.slice(0, 10).map(r => r.id), { fetchImpl }).catch(() => {})
  }
  return results
}

function collectCandidateUrls(primary, list) {
  const seen = new Set()
  const out = []
  for (const raw of [primary, ...(Array.isArray(list) ? list : [])]) {
    const href = safeHttpsUrl(raw)
    if (href && !seen.has(href)) {
      seen.add(href)
      out.push(href)
    }
  }
  return out
}

async function probeFlacHeader(url, headers, fetchImpl, signal) {
  const controller = new AbortController()
  const onAbort = () => controller.abort()
  if (signal?.aborted) return null
  signal?.addEventListener?.('abort', onAbort, { once: true })
  const timer = setTimeout(() => controller.abort(), PROBE_TIMEOUT_MS)
  try {
    const res = await fetchImpl(url, {
      headers: { ...headers, Range: 'bytes=0-63' },
      signal: controller.signal,
    })
    if (!res?.ok && res?.status !== 206) {
      try { await res?.body?.cancel?.() } catch {}
      return null
    }
    const buf = Buffer.from(await res.arrayBuffer())
    return parseFlacStreamInfo(buf)
  } catch {
    return null
  } finally {
    clearTimeout(timer)
    signal?.removeEventListener?.('abort', onAbort)
  }
}

async function resolveStream(id, { apiKey = '', quality = 'best', force = false, fetchImpl = fetch, signal, probeHeader = true } = {}) {
  const trackId = String(id || '')
  if (!TRACK_ID.test(trackId)) throw new Error('Invalid Kouzu track ID')
  const key = normalizeApiKey(apiKey)
  if (!key) throw new Error(KEY_REQUIRED_MESSAGE)

  const tier = quality === 'saver' ? 'saver' : 'best'
  const cacheKey = `${trackId}:${tier}`
  const cached = streamCache.get(cacheKey)
  if (!force && cached && cached.expiresAt > Date.now() && cached.keyHash === key.slice(-8)) {
    return cached
  }
  if (!force && resolving.has(cacheKey)) return resolving.get(cacheKey)

  const job = (async () => {
    const controller = new AbortController()
    const onAbort = () => controller.abort()
    if (signal?.aborted) controller.abort()
    else signal?.addEventListener?.('abort', onAbort, { once: true })
    const timer = setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS)
    let payload
    try {
      const res = await fetchImpl(`${BASE}/api/v1/stream?id=${encodeURIComponent(trackId)}`, {
        headers: {
          Accept: 'application/json',
          'X-API-Key': key,
          Authorization: `Bearer ${key}`,
        },
        signal: controller.signal,
      })
      if (res.status === 401) throw new Error(INVALID_KEY_MESSAGE)
      if (res.status === 429) throw new Error(QUOTA_EXCEEDED_MESSAGE)
      if (res.status === 404) {
        queueCatalog([trackId], { fetchImpl }).catch(() => {})
        throw new Error(NOT_CACHED_MESSAGE)
      }
      if (!res.ok) throw new Error(`Kouzu stream lookup returned HTTP ${res.status}`)
      payload = await res.json()
    } finally {
      clearTimeout(timer)
      signal?.removeEventListener?.('abort', onAbort)
    }

    const available = payload?.available && typeof payload.available === 'object' ? payload.available : {}
    const flacUrls = available.lossless === false ? [] : collectCandidateUrls(payload?.losslessUrl, payload?.losslessUrls)
    const m4aUrls = available.m4a === false ? [] : collectCandidateUrls(payload?.m4aUrl, payload?.m4aUrls)

    const useM4a = (tier === 'saver' && m4aUrls.length > 0) || (!flacUrls.length && m4aUrls.length > 0)
    const urls = useM4a ? m4aUrls : flacUrls
    if (!urls.length) {
      queueCatalog([trackId], { fetchImpl }).catch(() => {})
      throw new Error(NOT_CACHED_MESSAGE)
    }
    if (!flacUrls.length && tier !== 'saver') {
      queueCatalog([trackId], { fetchImpl }).catch(() => {})
    }

    const headers = { Authorization: `Bearer ${key}` }
    const streamQuality = useM4a
      ? { codec: 'aac', lossless: 0, bit_depth: null, sample_rate: null, bitrate: 320 }
      : { codec: 'flac', lossless: 1, bit_depth: null, sample_rate: null, bitrate: null }

    if (!useM4a && probeHeader) {
      const info = await probeFlacHeader(urls[0], headers, fetchImpl, signal)
      if (info) {
        streamQuality.bit_depth = info.bitDepth
        streamQuality.sample_rate = info.sampleRate
      }
    }

    const entry = {
      url: urls[0],
      fallbackUrls: urls.slice(1),
      headers,
      mime: useM4a ? 'audio/mp4' : 'audio/flac',
      ext: useM4a ? 'm4a' : 'flac',
      preview: false,
      expiresAt: expiryOfUrl(urls[0]),
      keyHash: key.slice(-8),
      quality: streamQuality,
    }
    if (streamCache.size > 200) streamCache.delete(streamCache.keys().next().value)
    streamCache.set(cacheKey, entry)
    return entry
  })().finally(() => resolving.delete(cacheKey))

  resolving.set(cacheKey, job)
  return job
}

async function checkApiKey(apiKey, { fetchImpl = fetch } = {}) {
  const key = normalizeApiKey(apiKey)
  if (!key) return { ok: false, error: 'Enter a Kouzu API key first.' }
  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS)
  try {
    const res = await fetchImpl(`${BASE}/api/v1/user/usage`, {
      headers: { Accept: 'application/json', 'X-API-Key': key, Authorization: `Bearer ${key}` },
      signal: controller.signal,
    })
    if (res.status === 401) return { ok: false, error: INVALID_KEY_MESSAGE }
    if (!res.ok) return { ok: false, error: `Kouzu returned HTTP ${res.status}` }
    const data = await res.json().catch(() => ({}))
    return {
      ok: true,
      usageToday: Number.isFinite(Number(data?.usageToday)) ? Number(data.usageToday) : null,
      dailyLimit: Number.isFinite(Number(data?.dailyLimit)) ? Number(data.dailyLimit) : null,
      remainingToday: Number.isFinite(Number(data?.remainingToday)) ? Number(data.remainingToday) : null,
      streamLimit: data?.streamLimit || 'unlimited',
    }
  } catch (error) {
    return { ok: false, error: error?.message || 'Could not reach Kouzu.' }
  } finally {
    clearTimeout(timer)
  }
}

function base64Url(buf) {
  return Buffer.from(buf).toString('base64').replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/g, '')
}

function cancelOAuthConnect() {
  if (activeOAuthCancel) {
    const cancel = activeOAuthCancel
    activeOAuthCancel = null
    cancel()
  }
}

/**
 * Connect to Kouzu (Muzo Data) using OAuth2 + PKCE S256 over a loopback callback.
 * Opens the system browser to https://data.kouzu.in/api/connect/authorize and
 * exchanges the one-time code at POST /api/connect/token for the user's API key.
 */
function connectWithOAuth({ openUrl, fetchImpl = fetch, timeoutMs = 180000 } = {}) {
  cancelOAuthConnect()
  return new Promise((resolve, reject) => {
    const verifier = base64Url(crypto.randomBytes(32))
    const challenge = base64Url(crypto.createHash('sha256').update(verifier).digest())
    const state = crypto.randomBytes(16).toString('hex')
    let settled = false
    let server = null
    let timer = null

    const finish = (err, value) => {
      if (settled) return
      settled = true
      if (timer) clearTimeout(timer)
      if (activeOAuthCancel === cancel) activeOAuthCancel = null
      try { server?.close() } catch {}
      if (err) reject(err)
      else resolve(value)
    }

    const cancel = () => finish(new Error('Kouzu sign-in was cancelled.'))
    activeOAuthCancel = cancel

    const htmlPage = (title, message) => `<!doctype html><html><head><meta charset="utf-8"><title>${title}</title>
<style>body{font-family:system-ui,-apple-system,sans-serif;background:#0d0d12;color:#f5f5f7;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0}
.card{max-width:420px;padding:28px 32px;border-radius:16px;background:#171720;border:1px solid rgba(255,255,255,.1);text-align:center}
h1{font-size:18px;margin:0 0 10px}p{font-size:14px;color:#a1a1aa;margin:0;line-height:1.5}</style></head>
<body><div class="card"><h1>${title}</h1><p>${message}</p></div></body></html>`

    server = http.createServer(async (req, res) => {
      try {
        const parsed = new URL(req.url || '/', 'http://localhost')
        if (parsed.pathname !== '/kouzu/callback') {
          res.writeHead(404, { 'content-type': 'text/plain' })
          res.end('Not found')
          return
        }
        const error = parsed.searchParams.get('error')
        const returnedState = parsed.searchParams.get('state')
        const code = parsed.searchParams.get('code')
        if (error) {
          res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' })
          res.end(htmlPage('Sign-in cancelled', 'You can close this tab and return to Lokal.'))
          finish(new Error('Kouzu sign-in was cancelled.'))
          return
        }
        if (!code || returnedState !== state) {
          res.writeHead(400, { 'content-type': 'text/html; charset=utf-8' })
          res.end(htmlPage('Invalid sign-in response', 'Please try connecting again from Lokal.'))
          finish(new Error('Kouzu sign-in state mismatch. Please try again.'))
          return
        }
        const port = server.address().port
        const redirectUri = `http://localhost:${port}/kouzu/callback`
        const tokenRes = await fetchImpl(`${BASE}/api/connect/token`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
          body: JSON.stringify({ code, redirect_uri: redirectUri, code_verifier: verifier }),
        })
        const data = await tokenRes.json().catch(() => ({}))
        const apiKey = normalizeApiKey(data?.apiKey)
        if (!tokenRes.ok || !apiKey) {
          res.writeHead(502, { 'content-type': 'text/html; charset=utf-8' })
          res.end(htmlPage('Could not complete sign-in', 'Please try again or paste your API key manually in Lokal.'))
          finish(new Error(data?.error || data?.message || 'Kouzu did not return an API key.'))
          return
        }
        res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' })
        res.end(htmlPage('Connected to Kouzu', 'Your Kouzu lossless streaming key has been saved in Lokal. You can close this tab.'))
        finish(null, {
          ok: true,
          apiKey,
          user: data?.user || null,
          isNewUser: !!data?.isNewUser,
        })
      } catch (err) {
        try {
          res.writeHead(500, { 'content-type': 'text/plain' })
          res.end('Internal error')
        } catch {}
        finish(err instanceof Error ? err : new Error(String(err)))
      }
    })

    server.once('error', err => finish(err))
    server.listen(0, '127.0.0.1', () => {
      const port = server.address().port
      const redirectUri = `http://localhost:${port}/kouzu/callback`
      const authUrl = new URL(`${BASE}/api/connect/authorize`)
      authUrl.searchParams.set('app', 'Lokal')
      authUrl.searchParams.set('state', state)
      authUrl.searchParams.set('redirect_uri', redirectUri)
      authUrl.searchParams.set('code_challenge', challenge)
      authUrl.searchParams.set('code_challenge_method', 'S256')
      timer = setTimeout(() => finish(new Error('Kouzu sign-in timed out. Please try again.')), timeoutMs)
      try {
        Promise.resolve(openUrl(authUrl.href)).catch(err => finish(err))
      } catch (err) {
        finish(err)
      }
    })
  })
}

function clearCache() {
  streamCache.clear()
  resolving.clear()
}

module.exports = {
  BASE,
  API_HOST,
  TRACK_ID,
  KEY_REQUIRED_MESSAGE,
  INVALID_KEY_MESSAGE,
  QUOTA_EXCEEDED_MESSAGE,
  NOT_CACHED_MESSAGE,
  normalizeApiKey,
  trackUrl,
  idFromUrl,
  parseFlacStreamInfo,
  queueCatalog,
  searchTracks,
  resolveStream,
  checkApiKey,
  connectWithOAuth,
  cancelOAuthConnect,
  clearCache,
}
