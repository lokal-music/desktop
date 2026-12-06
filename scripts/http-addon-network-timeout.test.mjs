import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const addons = require('../electron/online/addons.js')
const { getJson } = addons

function memoryDb() {
  const settings = new Map()
  return {
    prepare(sql) {
      if (sql.startsWith('SELECT value FROM settings')) return { get: key => (settings.has(key) ? { value: settings.get(key) } : undefined) }
      if (sql.startsWith('INSERT OR REPLACE INTO settings')) return { run: (key, value) => { settings.set(key, value) } }
      throw new Error(`Unexpected SQL: ${sql}`)
    },
  }
}

const jsonRes = (body, status = 200) => ({
  status,
  ok: status >= 200 && status < 300,
  text: async () => JSON.stringify(body),
})

async function installTestAddon(db, id = 'test.http.addon') {
  return addons.install(db, `https://${id}.example/manifest.json`, {
    fetchImpl: async () => jsonRes({ id, name: 'Test Addon', version: '1.0.0', resources: ['search', 'stream'] }),
  })
}

test('automatic HTTP metadata deadline aborts the actual request', async () => {
  let requested = 0
  let aborted = false
  const fetchImpl = (_url, options) => new Promise((_resolve, reject) => {
    requested++
    assert.equal(options.redirect, 'manual')
    assert.equal(options.signal.aborted, false)
    options.signal.addEventListener('abort', () => {
      aborted = true
      const error = new Error('The operation was aborted.')
      error.name = 'AbortError'
      reject(error)
    }, { once: true })
  })
  await assert.rejects(
    getJson('https://addon.example/stream/track', { fetchImpl, timeoutMs: 12 }),
    /took too long to answer/,
  )
  assert.equal(requested, 1)
  assert.equal(aborted, true)
})

test('a successful response can finish before its deadline', async () => {
  const fetchImpl = async () => ({
    status: 200, ok: true,
    text: async () => JSON.stringify({ url: 'https://audio.example/stream.flac', quality: 'LOSSLESS' }),
  })
  const result = await getJson('https://addon.example/stream/track', { fetchImpl, timeoutMs: 50 })
  assert.equal(result.quality, 'LOSSLESS')
})

test('empty search results are not cached in addons.search, while non-empty results are', async () => {
  const db = memoryDb()
  const { key } = await installTestAddon(db, 'test.empty.cache')
  let calls = 0
  const fetchImpl = async () => {
    calls++
    if (calls === 1) return jsonRes({ tracks: [] })
    return jsonRes({ tracks: [{ id: 't1', title: 'Found', artist: 'Artist' }] })
  }
  const first = await addons.search(db, key, 'transient miss', { fetchImpl })
  assert.deepEqual(first, [])
  assert.equal(calls, 1)
  // Second call MUST hit the addon again instead of returning a poisoned empty cache entry.
  const second = await addons.search(db, key, 'transient miss', { fetchImpl })
  assert.equal(second.length, 1)
  assert.equal(second[0].id, 't1')
  assert.equal(calls, 2)
  // Third call hits the cache since the second returned non-empty results.
  const third = await addons.search(db, key, 'transient miss', { fetchImpl })
  assert.equal(third.length, 1)
  assert.equal(calls, 2)
})

test('concurrent identical addons.search calls are deduplicated into 1 HTTP request', async () => {
  const db = memoryDb()
  const { key } = await installTestAddon(db, 'test.search.dedupe')
  let calls = 0
  let release
  const fetchImpl = () => {
    calls++
    return new Promise(resolve => {
      release = () => resolve(jsonRes({ tracks: [{ id: 'd1', title: 'Shared', artist: 'Artist' }] }))
    })
  }
  const p1 = addons.search(db, key, 'same query', { fetchImpl })
  const p2 = addons.search(db, key, 'SAME QUERY', { fetchImpl })
  const p3 = addons.search(db, key, '  same query  ', { fetchImpl })
  await Promise.resolve()
  assert.equal(calls, 1, 'identical concurrent searches should share one HTTP request')
  release()
  const [r1, r2, r3] = await Promise.all([p1, p2, p3])
  assert.equal(r1[0].id, 'd1')
  assert.equal(r2[0].id, 'd1')
  assert.equal(r3[0].id, 'd1')
  assert.equal(calls, 1)
})

test('per-addon search concurrency is capped at 2 in-flight HTTP requests', async () => {
  const db = memoryDb()
  const { key } = await installTestAddon(db, 'test.search.concurrency')
  let active = 0
  let peak = 0
  const pending = []
  const fetchImpl = (url) => {
    active++
    peak = Math.max(peak, active)
    return new Promise(resolve => {
      pending.push(() => {
        active--
        const q = new URL(url).searchParams.get('q')
        resolve(jsonRes({ tracks: [{ id: q, title: q, artist: 'Artist' }] }))
      })
    })
  }
  const promises = ['query one', 'query two', 'query three', 'query four', 'query five']
    .map(q => addons.search(db, key, q, { fetchImpl }))
  await new Promise(resolve => setTimeout(resolve, 10))
  assert.equal(active, 2, 'at most 2 concurrent searches per addon')
  assert.equal(peak, 2)
  while (pending.length) {
    pending.shift()()
    await new Promise(resolve => setTimeout(resolve, 5))
    assert.ok(peak <= 2, `peak concurrency exceeded 2: ${peak}`)
  }
  const results = await Promise.all(promises)
  assert.equal(results.length, 5)
  assert.equal(peak, 2)
})

test('resolveStream isolates short-timeout automatic prepares from full-timeout playback and retries 504', async () => {
  const db = memoryDb()
  const { key } = await installTestAddon(db, 'test.stream.retry')
  let attempts = 0
  const fetchImpl = async () => {
    attempts++
    if (attempts === 1) return jsonRes({ error: 'Gateway Timeout' }, 504)
    return jsonRes({ url: 'https://cdn.example/audio.flac', format: 'flac' })
  }
  const stream = await addons.resolveStream(db, key, 'track-504', { fetchImpl })
  assert.equal(stream.url, 'https://cdn.example/audio.flac')
  assert.equal(attempts, 2, '504 should be retried once')

  // Short-timeout in-flight prepare must not starve a concurrent full-timeout playback resolve.
  let resolveSlow
  let slowCalls = 0
  const tieredFetch = (_url, options) => {
    slowCalls++
    return new Promise((resolve, reject) => {
      options.signal.addEventListener('abort', () => {
        const err = new Error('aborted')
        err.name = 'AbortError'
        reject(err)
      }, { once: true })
      if (slowCalls === 2) resolveSlow = () => resolve(jsonRes({ url: 'https://cdn.example/full.flac', format: 'flac' }))
    })
  }
  const shortPromise = addons.resolveStream(db, key, 'track-tier', { fetchImpl: tieredFetch, timeoutMs: 25 })
  const fullPromise = addons.resolveStream(db, key, 'track-tier', { fetchImpl: tieredFetch, timeoutMs: 15000 })
  await assert.rejects(shortPromise, /took too long to answer/)
  assert.equal(slowCalls, 2, 'full-timeout caller must not share short-timeout in-flight promise')
  resolveSlow()
  const fullStream = await fullPromise
  assert.equal(fullStream.url, 'https://cdn.example/full.flac')
})
