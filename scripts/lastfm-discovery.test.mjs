import assert from 'node:assert/strict'
import { test } from 'node:test'
import discovery from '../electron/lastfmDiscovery.js'

const { loadLastfmDiscovery, quickPicksFromHistory } = discovery
const now = 1_800_000_000_000
const seconds = now / 1000
const settings = { lastfm_api_key: 'test-key', lastfm_username: 'listener' }
const event = (name, artist, timestamp = seconds - 60) => ({ name, artist: { '#text': artist }, date: { uts: String(timestamp) } })
const recent = (tracks, totalPages = 1) => ({ recenttracks: { track: tracks, '@attr': { totalPages: String(totalPages) } } })

function provider(overrides = {}) {
  const calls = []
  const call = async (method, params) => {
    calls.push({ method, params })
    if (overrides[method]) return overrides[method](params)
    if (method === 'user.getRecentTracks') return recent([event('Seed', 'Artist')])
    if (method === 'user.getTopTracks') return { toptracks: { track: [event('Monthly Seed', 'Artist')] } }
    if (method === 'user.getTopArtists') return { topartists: { artist: Array.from({ length: 35 }, (_, i) => ({ name: `Artist ${i}` })) } }
    if (method === 'user.getTopAlbums') return { topalbums: { album: Array.from({ length: 35 }, (_, i) => ({ name: `Album ${i}`, artist: { name: `Artist ${i}` } })) } }
    if (method === 'track.getSimilar') return { similartracks: { track: Array.from({ length: 40 }, (_, i) => event(`Similar ${params.track} ${i}`, 'Discovery Artist')) } }
    if (method === 'artist.getSimilar') return { similarartists: { artist: [{ name: 'Related Artist' }] } }
    if (method === 'artist.getTopTracks') return { toptracks: { track: Array.from({ length: 30 }, (_, i) => event(`Catalogue ${params.page} ${i}`, params.artist)) } }
    throw new Error(`Unexpected method ${method}`)
  }
  return { call, calls }
}

test('weekly aggregation excludes old/future/now-playing entries and ranks by count then recency', () => {
  const track = (title, age, artist = 'Artist') => ({ title, artist, scrobbledAt: seconds - age })
  const result = quickPicksFromHistory([
    track('Frequent', 30), track('frequent', 60, 'ARTIST'), track('Frequent', 120),
    track('Recent', 10), track('Older', 20), track('Boundary', 7 * 86400),
    track('Too old', 7 * 86400 + 1), track('Future', -60), { title: 'Playing', artist: 'Artist' },
  ], now)
  assert.deepEqual(result.map(t => [t.title, t.scrobbleCount]), [['Frequent', 3], ['Recent', 1], ['Older', 1], ['Boundary', 1]])
})

test('Quick Picks count the full seven-day window while History keeps 100 completed scrobbles', async () => {
  const { call, calls } = provider({
    'user.getRecentTracks': params => {
      if (!params.from) return recent([
        { ...event('Now playing', 'Artist'), '@attr': { nowplaying: 'true' } },
        ...Array.from({ length: 101 }, (_, i) => event(`History ${i}`, 'Artist', seconds - i - 1)),
      ])
      if (params.page === '1') return recent(Array.from({ length: 200 }, (_, i) => event(i < 100 ? 'First page' : `Other ${i}`, 'Artist', seconds - i - 1)), 2)
      return recent(Array.from({ length: 150 }, (_, i) => event('Beyond history', 'Other Artist', seconds - i - 1000)), 2)
    },
  })
  const result = await loadLastfmDiscovery(settings, call, { now })
  assert.deepEqual(result.quickPicks.slice(0, 2).map(t => [t.title, t.scrobbleCount]), [['Beyond history', 150], ['First page', 100]])
  assert.equal(result.history.length, 100)
  assert.equal(result.history[0].title, 'History 0')
  assert.equal(result.history.at(-1).title, 'History 99')
  const weeklyCalls = calls.filter(c => c.method === 'user.getRecentTracks' && c.params.from)
  assert.deepEqual(weeklyCalls.map(c => c.params.page), ['1', '2'])
  for (const { params } of weeklyCalls) {
    assert.equal(params.from, String(seconds - 7 * 86400))
    assert.equal(params.to, String(seconds))
  }
  assert.ok(!calls.some(c => c.method === 'user.getTopTracks' && c.params.period === '7day'))
})

test('monthly account shelves are capped at 30; refresh changes the provider candidate pool', async () => {
  const { call, calls } = provider()
  const first = await loadLastfmDiscovery(settings, call, { now, page: 0 })
  const next = await loadLastfmDiscovery(settings, call, { now, page: 1 })
  assert.equal(first.artists.length, 30)
  assert.equal(first.albums.length, 30)
  assert.equal(first.freshFinds.length, 30)
  for (const { params } of calls.filter(c => ['user.getTopArtists', 'user.getTopAlbums'].includes(c.method))) {
    assert.equal(params.period, '1month')
    assert.equal(params.limit, '30')
  }
  assert.ok(calls.some(c => c.method === 'artist.getTopTracks' && c.params.page === '2'))
  assert.notDeepEqual(next.freshFinds, first.freshFinds)
  assert.ok(next.candidates.some(t => !first.candidates.some(previous => previous.title === t.title)))
})

test('a failed weekly page reports unavailable counts rather than a partial chart; empty shelves clear', async () => {
  const { call } = provider({
    'user.getRecentTracks': params => !params.from ? recent([]) : params.page === '1'
      ? recent([event('Partial', 'Artist')], 2) : { error: 29, message: 'Rate limited' },
    'user.getTopArtists': () => ({ topartists: { artist: [] } }),
    'user.getTopAlbums': () => ({ error: 11, message: 'Unavailable' }),
  })
  const result = await loadLastfmDiscovery(settings, call, { now })
  assert.equal(result.quickPicks, null)
  assert.equal(result.albums, null)
  assert.deepEqual(result.history, [])
  assert.deepEqual(result.artists, [])
  assert.ok(result.warnings.some(message => message.includes('Rate limited')))
})

test('disabled Last.fm does not make provider calls', async () => {
  const { call, calls } = provider()
  const result = await loadLastfmDiscovery({ ...settings, lastfm_enabled: '0' }, call)
  assert.ok(result.error)
  assert.equal(calls.length, 0)
})

test('later pages reuse seeds but refresh recommendation requests; expiry and force reload seeds', async () => {
  const { call, calls } = provider()
  const seedCount = () => calls.filter(c => c.method.startsWith('user.')).length
  await loadLastfmDiscovery(settings, call, { now, page: 0 })
  const initial = seedCount()
  const before = calls.length
  await loadLastfmDiscovery(settings, call, { now: now + 1000, page: 1 })
  assert.equal(seedCount(), initial)
  assert.ok(calls.length > before)
  await loadLastfmDiscovery(settings, call, { now: now + 2000, page: 2, force: true })
  assert.equal(seedCount(), initial * 2)
  await loadLastfmDiscovery(settings, call, { now: now + 302000, page: 3 })
  assert.equal(seedCount(), initial * 3)
  await loadLastfmDiscovery(settings, call, { now: now + 303000, page: 0 })
  assert.equal(seedCount(), initial * 4)
})

test('seed caching isolates accounts and credentials and does not cache partial failures', async () => {
  let failed = true
  const { call, calls } = provider({
    'user.getTopAlbums': () => failed ? { error: 11, message: 'Unavailable' } : { topalbums: { album: [] } },
  })
  const seedCount = () => calls.filter(c => c.method === 'user.getTopAlbums').length
  await loadLastfmDiscovery(settings, call, { now, page: 0 })
  failed = false
  await loadLastfmDiscovery(settings, call, { now, page: 1 })
  assert.equal(seedCount(), 2)
  await loadLastfmDiscovery({ ...settings, lastfm_username: 'another-listener' }, call, { now, page: 2 })
  await loadLastfmDiscovery({ ...settings, lastfm_api_key: 'changed-test-key' }, call, { now, page: 3 })
  assert.equal(seedCount(), 4)
})

test('uncatalogued scrobbles still produce discovery from related artist catalogues', async () => {
  const { call } = provider({ 'track.getSimilar': () => ({ error: 6, message: 'Track not found' }) })
  const result = await loadLastfmDiscovery(settings, call, { now })
  assert.equal(result.freshFinds.length, 30)
  assert.ok(result.candidates.some(track => track.artist === 'Related Artist'))
  assert.ok(!result.warnings.some(message => message.includes('Track not found')))
})

test('Last.fm Dec 2026 Pro error 33 returns structured proRequired error in discovery and catalogue', async () => {
  const { readFileSync } = await import('node:fs')
  const { default: scrobbler } = await import('../electron/lastfmScrobbler.js')
  const { default: catalogue } = await import('../electron/discoveryCatalogue.js')

  assert.equal(scrobbler.isLastfmProError(403, { error: 33, message: 'API key must have an active Pro subscription to call this method' }), true)
  assert.equal(scrobbler.isLastfmProError({ error: 33 }), true)
  assert.equal(scrobbler.isLastfmProError(403, {}), true)
  assert.equal(scrobbler.isLastfmProError(200, { message: 'This method requires an active Last.fm Pro subscription' }), true)
  assert.equal(scrobbler.isLastfmProError(200, { error: 29, message: 'Rate limit exceeded' }), false)

  const proReject = async () => ({ error: 33, httpStatus: 403, message: 'API key must have an active Pro subscription to call this method' })
  const disc = await loadLastfmDiscovery(settings, proReject, { now })
  assert.equal(disc.proRequired, true)
  assert.match(disc.error, /Last\.fm Pro/i)
  assert.match(disc.error, /ListenBrainz/i)

  const cat = await catalogue.lastfmCatalogue(settings, proReject, { type: 'album', artist: 'Radiohead', album: 'OK Computer' })
  assert.equal(cat.proRequired, true)
  assert.match(cat.error, /Last\.fm Pro/i)

  const serverRoute = readFileSync(new URL('../server/routes/lastfm.js', import.meta.url), 'utf8')
  assert.ok(serverRoute.includes("lastfmCall('auth.getToken'"), 'POST /connect should validate with free auth.getToken')
  assert.ok(!serverRoute.includes("artist: 'Radiohead'"), 'POST /connect must not probe Pro-gated artist.getInfo')
})
