import test from 'node:test'
import assert from 'node:assert/strict'
import {
  AUTOMATIC_HTTP_BUDGET_MS,
  AUTOMATIC_HTTP_COOLDOWN_MS,
  AUTOMATIC_HTTP_FAILURE_THRESHOLD,
  AUTOMATIC_HTTP_PREPARE_BUDGET_MS,
  automaticHttpAddonHealth,
  createHttpAddonHealth,
  isHttpAddonSource,
  isTransientAddonFailure,
} from '../src/onlineAddonHealth.mjs'
import {
  playbackAvailability, searchHttpAddonWithinBudget,
  resolveRecommendationTracks,
} from '../src/recommendations.js'

const first = { id: 'a-0123456789', label: 'First HTTP', addon: true, package: false }
const second = { id: 'a-abcdef0123', label: 'Second HTTP', addon: true, package: false }
const native = { id: 'a-bbbb222222', label: 'Morneye', addon: true, package: true }
const candidate = { title: 'Track', artist: 'Artist' }
const match = (provider) => ({ ...candidate, id: 'stream-1', provider })
const ghost = (item) => ({
  ...item, id: 'saved', file_path: 'ghost://addon/abcdef0123/stream-1',
})

test('Morneye packages retain their long preparation window, HTTP uses 6s budgets and 2-strike 30s cooldown', () => {
  assert.equal(isHttpAddonSource(first), true)
  assert.equal(isHttpAddonSource(native), false)
  assert.equal(isHttpAddonSource({ id: 'yt' }), false)
  assert.equal(AUTOMATIC_HTTP_BUDGET_MS, 6000)
  assert.equal(AUTOMATIC_HTTP_PREPARE_BUDGET_MS, 6000)
  assert.equal(AUTOMATIC_HTTP_COOLDOWN_MS, 30000)
  assert.equal(AUTOMATIC_HTTP_FAILURE_THRESHOLD, 2)
})

test('automatic HTTP lookup has one deadline across all alternate queries', async () => {
  const attempted = []
  const client = { onlineSearch: (query) => {
    attempted.push(query)
    return new Promise(() => {})
  } }
  await assert.rejects(
    searchHttpAddonWithinBudget(first, candidate, client, { budgetMs: 12 }),
    /HTTP addon lookup timed out/,
  )
  assert.deepEqual(attempted, ['Artist Track'])
})

test('1 transient failure does not trip cooldown; 2 consecutive transient failures do; HTTP 429 is transient', () => {
  let clock = 1000
  const health = createHttpAddonHealth({ now: () => clock })
  assert.equal(isTransientAddonFailure('The addon is limiting requests right now (HTTP 429).'), true)
  assert.equal(isTransientAddonFailure('Rate limit exceeded'), true)
  assert.equal(isTransientAddonFailure('HTTP 403'), false)

  // First transient failure must NOT blacklist the addon.
  health.failed(first, 'HTTP 502')
  assert.equal(health.shouldSkip(first, [first, second]), false, 'single transient failure must not trip cooldown')
  assert.equal(health.shouldSkip(native, [first, native]), false)

  // A success resets the consecutive failure counter.
  health.succeeded(first)
  health.failed(first, 'The addon is limiting requests right now (HTTP 429).')
  assert.equal(health.shouldSkip(first, [first, second]), false, 'first failure after success must not trip cooldown')

  // Second consecutive transient failure trips the 30s cooldown.
  health.failed(first, 'HTTP 429')
  assert.equal(health.shouldSkip(first, [first, second]), true, 'two consecutive transient failures trip cooldown')

  // If every HTTP source is cooling, probe only the highest-priority one.
  health.failed(second, 'The addon took too long to answer.')
  health.failed(second, 'The addon took too long to answer.')
  assert.equal(health.shouldSkip(first, [first, second]), false, 'probe first source if both are down')
  assert.equal(health.shouldSkip(second, [first, second]), true)

  // Cooldown expires after 30s and resets the failure count.
  clock += 30001
  assert.equal(health.shouldSkip(first, [first, second]), false)
  health.failed(first, 'HTTP 503')
  assert.equal(health.shouldSkip(first, [first, second]), false, 'fresh failure after cooldown expiry needs 2 strikes again')
  health.failed(first, 'HTTP 503')
  assert.equal(health.shouldSkip(first, [first, second]), true)
  health.succeeded(first)
  assert.equal(health.shouldSkip(first, [first, second]), false)

  // Non-transient authentication errors never enter cooldown.
  health.failed(first, 'HTTP 403')
  health.failed(first, 'HTTP 403')
  assert.equal(health.shouldSkip(first, [first, second]), false, 'authentication errors require action, not cooldown')
})

test('HTTP add-on preparation uses the short deadline, not 15 minutes', async () => {
  const signals = []
  const client = { onlinePrepare: (_provider, _id, _force, options) => {
    signals.push(options.signal)
    return new Promise(() => {})
  } }
  const errors = []
  const unavailable = await playbackAvailability(
    match(first.id), first.id, client, 12,
    error => errors.push(error), () => {}, { packageAddon: false },
  )
  assert.equal(unavailable, 'unavailable')
  assert.match(String(errors[0]), /timed out/)
  assert.equal(signals[0].aborted, true)
})

test('a broken first HTTP add-on falls back and is bypassed after 2 consecutive transient failures', async () => {
  automaticHttpAddonHealth.reset()
  const counts = new Map()
  const client = {
    onlineSearch: async (_query, provider) => {
      counts.set(provider, (counts.get(provider) || 0) + 1)
      return provider === first.id
        ? { error: 'The addon answered with an error (HTTP 502).' }
        : { results: [match(provider)] }
    },
    onlinePrepare: async () => ({ ok: true }),
    onlineSave: async entries => entries.map(ghost),
    searchTracks: async () => [],
  }
  try {
    const options = { searchLocal: false, sources: [first, second], prepareTimeoutMs: 500 }
    // Track 1: first fails once -> falls back to second, not yet cooling.
    const one = await resolveRecommendationTracks([candidate], client, options)
    assert.equal(one.length, 1)
    assert.equal(counts.get(first.id), 1)
    assert.equal(counts.get(second.id), 1)
    // Track 2: first is still tried once more; second consecutive failure trips cooldown.
    const two = await resolveRecommendationTracks([{ title: 'Track', artist: 'Artist', album: 'Other' }], client, options)
    assert.equal(two.length, 1)
    assert.equal(counts.get(first.id), 2)
    assert.equal(counts.get(second.id), 2)
    // Track 3: first is now cooling and skipped immediately.
    const three = await resolveRecommendationTracks([{ title: 'Track', artist: 'Artist', album: 'Third' }], client, options)
    assert.equal(three.length, 1)
    assert.equal(counts.get(first.id), 2, 'unhealthy source skipped after 2 consecutive transient failures')
    assert.equal(counts.get(second.id), 3)
  } finally { automaticHttpAddonHealth.reset() }
})

test('primary HTTP add-on search does not speculatively fire lower-priority HTTP add-ons', async () => {
  automaticHttpAddonHealth.reset()
  const searched = []
  const client = {
    onlineSearch: async (_query, provider) => {
      searched.push(provider)
      return { results: [match(provider)] }
    },
    onlinePrepare: async () => ({ ok: true }),
    onlineSave: async entries => entries.map(ghost),
    searchTracks: async () => [],
  }
  try {
    const resolved = await resolveRecommendationTracks([candidate], client, {
      searchLocal: false, sources: [first, second],
    })
    assert.equal(resolved.length, 1)
    assert.deepEqual(searched, [first.id], 'lower-priority HTTP addon must not be queried when primary succeeds')
  } finally { automaticHttpAddonHealth.reset() }
})

test('slow 2.5s HTTP addon search still gives stream prepare its own full 6s budget', async (t) => {
  automaticHttpAddonHealth.reset()
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'] })
  const events = []
  const client = {
    onlineSearch: (_query, provider) => new Promise(resolve => {
      events.push('search-start')
      setTimeout(() => {
        events.push('search-done')
        resolve({ results: [match(provider)] })
      }, 2500)
    }),
    onlinePrepare: () => new Promise(resolve => {
      events.push('prepare-start')
      setTimeout(() => {
        events.push('prepare-done')
        resolve({ ok: true })
      }, 2500)
    }),
    onlineSave: async entries => entries.map(ghost),
    searchTracks: async () => [],
  }
  try {
    const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve() }
    const pending = resolveRecommendationTracks([candidate], client, {
      searchLocal: false, sources: [first, second],
    })
    // Wait for search timer to be scheduled, then advance 2.5s.
    await flush()
    t.mock.timers.tick(2500)
    // Wait for prepare timer to be scheduled, then advance 2.5s (total 5s > old 3s shared budget).
    await flush()
    t.mock.timers.tick(2500)
    await flush()
    const resolved = await pending
    assert.equal(resolved.length, 1)
    assert.deepEqual(events, ['search-start', 'search-done', 'prepare-start', 'prepare-done'])
  } finally {
    t.mock.timers.reset()
    automaticHttpAddonHealth.reset()
  }
})

test('manual/only-source lookup keeps normal behavior and can recover a failed add-on', async () => {
  automaticHttpAddonHealth.reset()
  automaticHttpAddonHealth.failed(first, 'HTTP 502')
  automaticHttpAddonHealth.failed(first, 'HTTP 502')
  const calls = []
  const client = {
    onlineSearch: async (_q, provider) => { calls.push(provider); return { results: [match(provider)] } },
    onlinePrepare: async () => ({ ok: true }),
    onlineSave: async entries => entries.map(ghost),
    searchTracks: async () => [],
  }
  try {
    const result = await resolveRecommendationTracks([candidate], client, {
      searchLocal: false, sources: [first], timeoutMs: 400,
    })
    assert.equal(result.length, 1)
    assert.deepEqual(calls, [first.id], 'the only source is not disabled by its cooldown')
  } finally { automaticHttpAddonHealth.reset() }
})
