import assert from 'node:assert/strict'
import { test } from 'node:test'
import lbDiscovery from '../electron/listenbrainzDiscovery.js'

const { loadListenBrainzDiscovery, loadListenBrainzRadio, loadFreeSimilarMusic } = lbDiscovery

const now = 1_800_000_000_000
const sec = Math.floor(now / 1000)

function jsonResponse(body, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    json: async () => body,
  }
}

function makeMockFetch(handlers = {}) {
  const calls = []
  const fetchImpl = async (url, init = {}) => {
    calls.push({ url, headers: init.headers || {} })
    for (const [pattern, handler] of Object.entries(handlers)) {
      if (url.includes(pattern)) {
        return typeof handler === 'function' ? handler(url, init) : handler
      }
    }
    return jsonResponse({}, 404)
  }
  return { fetchImpl, calls }
}

test('loadListenBrainzDiscovery loads prioritized Daily/Weekly playlists, CF recs, listens, stats, and CAA artwork', async () => {
  const { fetchImpl, calls } = makeMockFetch({
    '/playlists/createdfor': () => jsonResponse({
      playlists: [
        {
          playlist: {
            identifier: 'https://listenbrainz.org/playlist/33333333-3333-3333-3333-333333333333',
            title: 'Weekly Exploration for listener',
            extension: { 'https://musicbrainz.org/doc/jspf#playlist': { additional_metadata: { algorithm_metadata: { source_patch: 'weekly-exploration' } } } },
          },
        },
        {
          playlist: {
            identifier: 'https://listenbrainz.org/playlist/11111111-1111-1111-1111-111111111111',
            title: 'Daily Jams for listener',
            extension: { 'https://musicbrainz.org/doc/jspf#playlist': { additional_metadata: { algorithm_metadata: { source_patch: 'daily-jams' } } } },
          },
        },
      ],
    }),
    '/playlist/11111111-1111-1111-1111-111111111111': () => jsonResponse({
      playlist: {
        title: 'Daily Jams for listener',
        annotation: '<p>Fresh daily picks</p>',
        extension: { 'https://musicbrainz.org/doc/jspf#playlist': { additional_metadata: { algorithm_metadata: { source_patch: 'daily-jams' } } } },
        track: [
          {
            title: 'Daily Song',
            creator: 'Daily Artist',
            album: 'Daily Album',
            duration: 215000,
            extension: { 'https://musicbrainz.org/doc/jspf#track': { additional_metadata: { caa_release_mbid: 'caa-daily-1' } } },
          },
        ],
      },
    }),
    '/playlist/33333333-3333-3333-3333-333333333333': () => jsonResponse({
      playlist: {
        title: 'Weekly Exploration for listener',
        annotation: 'New sounds',
        extension: { 'https://musicbrainz.org/doc/jspf#playlist': { additional_metadata: { algorithm_metadata: { source_patch: 'weekly-exploration' } } } },
        track: [
          { title: 'Explore Song', creator: 'Explore Artist', album: 'Explore Album', duration: 180000 },
        ],
      },
    }),
    '/cf/recommendation/user/listener/recording': () => jsonResponse({
      payload: {
        mbids: [
          { recording_mbid: 'rec-1', score: 0.95 },
          { recording_mbid: 'rec-2', score: 0.9 },
        ],
      },
    }),
    '/metadata/recording/': () => jsonResponse({
      'rec-1': {
        recording: { name: 'CF Song One', length: 240000 },
        artist: { name: 'CF Artist One' },
        release: { name: 'CF Album One', caa_release_mbid: 'caa-cf-1' },
      },
      'rec-2': {
        recording: { name: 'CF Song Two', length: 195000 },
        artist: { name: 'CF Artist Two' },
        release: { name: 'CF Album Two' },
      },
    }),
    '/listens?count=100': () => jsonResponse({
      payload: {
        listens: [
          { listened_at: sec - 60, track_metadata: { track_name: 'Repeat Track', artist_name: 'Repeat Artist', release_name: 'Repeat Album', additional_info: { duration_ms: 200000 } } },
          { listened_at: sec - 120, track_metadata: { track_name: 'Repeat Track', artist_name: 'Repeat Artist', release_name: 'Repeat Album' } },
          { listened_at: sec - 9 * 86400, track_metadata: { track_name: 'Old Track', artist_name: 'Old Artist' } },
        ],
      },
    }),
    '/stats/user/listener/artists?range=month': () => jsonResponse(null, 204),
    '/stats/user/listener/artists?range=quarter': () => jsonResponse({
      payload: { artists: [{ artist_name: 'Top LB Artist', listen_count: 42 }] },
    }),
    '/stats/user/listener/releases?range=month': () => jsonResponse({
      payload: { releases: [{ release_name: 'Top LB Album', artist_name: 'Top LB Artist', listen_count: 19, caa_release_mbid: 'caa-rel-1' }] },
    }),
  })

  const result = await loadListenBrainzDiscovery({ username: 'listener', token: 'tok-123', now, fetchImpl })

  assert.equal(result.source, 'listenbrainz')
  assert.equal(result.account, 'listener')
  assert.equal(result.warnings.length, 0)
  // Daily Jams is prioritized ahead of Weekly Exploration
  assert.deepEqual(result.mixes.map(m => m.title), ['Daily Jams for listener', 'Weekly Exploration for listener'])
  assert.equal(result.mixes[0].imageUrl, 'https://coverartarchive.org/release/caa-daily-1/front-250')
  assert.equal(result.mixes[0].subtitle, 'Fresh daily picks')
  assert.equal(result.mixes[0].tracks[0].duration, 215)
  // CF recommendations + CAA artwork
  assert.ok(result.freshFinds.some(t => t.title === 'CF Song One' && t.artwork_url === 'https://coverartarchive.org/release/caa-cf-1/front-250'))
  assert.ok(result.freshFinds.some(t => t.title === 'Explore Song'))
  // Recent listens & weekly Quick Picks
  assert.equal(result.history.length, 3)
  assert.deepEqual(result.quickPicks.map(t => [t.title, t.scrobbleCount]), [['Repeat Track', 2]])
  // Stats fallback (month 204 -> quarter) & releases CAA artwork
  assert.equal(result.artists[0].name, 'Top LB Artist')
  assert.equal(result.albums[0].title, 'Top LB Album')
  assert.equal(result.albums[0].artwork_url, 'https://coverartarchive.org/release/caa-rel-1/front-250')
  // Token header sent
  assert.equal(calls[0].headers.Authorization, 'Token tok-123')

  // 5-minute cache hit
  const callCount = calls.length
  const cached = await loadListenBrainzDiscovery({ username: 'listener', token: 'tok-123', now: now + 60_000, fetchImpl })
  assert.equal(calls.length, callCount)
  assert.equal(cached.mixes.length, 2)

  // Force refresh bypasses cache
  await loadListenBrainzDiscovery({ username: 'listener', token: 'tok-123', now: now + 61_000, force: true, fetchImpl })
  assert.ok(calls.length > callCount)
})

test('loadListenBrainzDiscovery handles partial failures gracefully without caching partial state', async () => {
  const { fetchImpl, calls } = makeMockFetch({
    '/playlists/createdfor': () => jsonResponse({ error: 'Upstream unavailable' }, 503),
    '/cf/recommendation/': () => jsonResponse(null, 204),
    '/listens?count=100': () => jsonResponse({
      payload: { listens: [{ listened_at: sec - 30, track_metadata: { track_name: 'Only Listen', artist_name: 'Solo Artist' } }] },
    }),
    '/stats/user/listener/artists': () => jsonResponse({ payload: { artists: [{ artist_name: 'Solo Artist', listen_count: 5 }] } }),
    '/stats/user/listener/releases': () => jsonResponse({ payload: { releases: [] } }),
  })

  const first = await loadListenBrainzDiscovery({ username: 'listener', now, fetchImpl })
  assert.equal(first.mixes, null)
  assert.equal(first.history.length, 1)
  assert.equal(first.artists[0].name, 'Solo Artist')
  assert.ok(first.warnings.length > 0)

  const afterFirst = calls.length
  await loadListenBrainzDiscovery({ username: 'listener', now: now + 1000, fetchImpl })
  assert.ok(calls.length > afterFirst, 'partial failures should not be cached')
})

test('loadListenBrainzRadio parses LB Radio JSPF tracks and requires a token', async () => {
  const noToken = await loadListenBrainzRadio({ artist: 'Radiohead', token: '' })
  assert.deepEqual(noToken.tracks, [])

  const { fetchImpl } = makeMockFetch({
    '/explore/lb-radio': () => jsonResponse({
      payload: {
        jspf: {
          playlist: {
            track: [
              { title: 'Creep', creator: 'Radiohead', album: 'Pablo Honey' },
              { title: 'Paranoid Android', creator: 'Radiohead', album: 'OK Computer' },
              { title: 'Teardrop', creator: 'Massive Attack', album: 'Mezzanine' },
            ],
          },
        },
      },
    }),
  })

  const res = await loadListenBrainzRadio({ artist: 'Radiohead', title: 'Creep', token: 'tok-abc', fetchImpl })
  assert.deepEqual(res.tracks.map(t => t.title), ['Paranoid Android', 'Teardrop'])
  assert.ok(res.tracks.every(t => t.source === 'listenbrainz'))
})

test('loadFreeSimilarMusic combines ListenBrainz Radio with zero-auth Deezer related artists and works keyless', async () => {
  const { fetchImpl } = makeMockFetch({
    'api.deezer.com/search/artist': () => jsonResponse({
      data: [{ id: 42, name: 'Daft Punk' }],
    }),
    'api.deezer.com/artist/42/related': () => jsonResponse({
      data: [
        { id: 101, name: 'Justice', picture_medium: 'https://cdn.deezer.com/justice.jpg' },
        { id: 102, name: 'Kavinsky', picture_medium: 'https://cdn.deezer.com/kavinsky.jpg' },
      ],
    }),
    'api.deezer.com/artist/101/top': () => jsonResponse({
      data: [{ title: 'D.A.N.C.E.', artist: { name: 'Justice' }, album: { title: 'Cross', cover_medium: 'https://cdn.deezer.com/cross.jpg' }, duration: 242 }],
    }),
    'api.deezer.com/artist/102/top': () => jsonResponse({
      data: [{ title: 'Nightcall', artist: { name: 'Kavinsky' }, album: { title: 'OutRun', cover_medium: 'https://cdn.deezer.com/outrun.jpg' }, duration: 258 }],
    }),
  })

  const res = await loadFreeSimilarMusic({ artist: 'Daft Punk', mode: 'artist', token: '', fetchImpl })
  assert.deepEqual(res.artists.map(a => a.name), ['Justice', 'Kavinsky'])
  assert.deepEqual(res.tracks.map(t => t.title), ['D.A.N.C.E.', 'Nightcall'])
  assert.ok(res.tracks.every(t => t.source === 'deezer'))
})
