import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { streamRef, downloadUrlFor, missingTrackDownloadUrl, providerLabel, downloadSourceLabel } from '../src/onlineTracks.js'

const require = createRequire(import.meta.url)
const kouzu = require('../electron/online/kouzu')
const sources = require('../electron/online/sources')
const { isKouzu } = require('../electron/download/args')

function buildFlacHeader({ sampleRate = 44100, channels = 2, bitDepth = 16 } = {}) {
  const buf = Buffer.alloc(42)
  buf.write('fLaC', 0, 'ascii')
  buf[4] = 0x80 // last-metadata-block + STREAMINFO (0)
  buf[5] = 0x00
  buf[6] = 0x00
  buf[7] = 34 // STREAMINFO length
  const sr = sampleRate & 0xfffff
  const ch = (channels - 1) & 0x7
  const bps = (bitDepth - 1) & 0x1f
  buf[18] = (sr >>> 12) & 0xff
  buf[19] = (sr >>> 4) & 0xff
  buf[20] = ((sr & 0x0f) << 4) | (ch << 1) | ((bps >>> 4) & 0x01)
  buf[21] = (bps & 0x0f) << 4
  return buf
}

test('Kouzu URL helpers validate IDs and round-trip cleanly', () => {
  const url = kouzu.trackUrl('R-hYM3BqTbA')
  assert.equal(url, 'https://data.kouzu.in/api/v1/stream/lossless?id=R-hYM3BqTbA')
  assert.equal(kouzu.idFromUrl(url), 'R-hYM3BqTbA')
  assert.equal(kouzu.idFromUrl('https://data.kouzu.in/api/v1/stream?id=dQw4w9WgXcQ'), 'dQw4w9WgXcQ')
  assert.equal(kouzu.idFromUrl('https://calm-bread.workers.dev/muzo/cnd/flac/lossless/R-hYM3BqTbA?exp=123'), 'R-hYM3BqTbA')
  assert.equal(kouzu.idFromUrl('http://data.kouzu.in/api/v1/stream/lossless?id=R-hYM3BqTbA'), null)
  assert.equal(kouzu.idFromUrl('https://user:pass@data.kouzu.in/api/v1/stream/lossless?id=R-hYM3BqTbA'), null)
  assert.equal(isKouzu(url), true)
  assert.equal(sources.sourceIdentity(url), 'kouzu:R-hYM3BqTbA')

  const ghost = { file_path: 'ghost://kouzu/online/R-hYM3BqTbA', source_url: url }
  assert.deepEqual(sources.streamRef(ghost), { provider: 'kouzu', id: 'R-hYM3BqTbA' })
  assert.deepEqual(streamRef(ghost), { provider: 'kouzu', id: 'R-hYM3BqTbA' })
  assert.equal(downloadUrlFor(ghost), url)
  assert.equal(missingTrackDownloadUrl({ source_ref: 'kouzu:R-hYM3BqTbA' }), url)
  assert.equal(providerLabel('kouzu'), 'Kouzu')
  assert.equal(downloadSourceLabel('kouzu'), 'Kouzu')
})

test('parseFlacStreamInfo reads exact sample rate, bit depth, and channels', () => {
  const cd = kouzu.parseFlacStreamInfo(buildFlacHeader({ sampleRate: 44100, channels: 2, bitDepth: 16 }))
  assert.deepEqual(cd, { sampleRate: 44100, bitDepth: 16, channels: 2 })

  const hiRes = kouzu.parseFlacStreamInfo(buildFlacHeader({ sampleRate: 96000, channels: 2, bitDepth: 24 }))
  assert.deepEqual(hiRes, { sampleRate: 96000, bitDepth: 24, channels: 2 })

  assert.equal(kouzu.parseFlacStreamInfo(Buffer.from('not flac data at all 1234567890')), null)
})

test('searchTracks uses free YTM search first and maps to Kouzu lossless items', async () => {
  let queuedUrl = null
  const results = await kouzu.searchTracks('self aware', {
    ytSearch: async () => [{
      videoId: 'R-hYM3BqTbA',
      title: 'Self Aware',
      artist: 'Temper City',
      artists: ['Temper City'],
      album: 'Single',
      duration: 195,
      thumbnail: 'https://lh3.googleusercontent.com/cover=w120-h120',
    }],
    fetchImpl: async (url) => {
      queuedUrl = String(url)
      return new Response(JSON.stringify({ cached: ['R-hYM3BqTbA'] }), { status: 200 })
    },
  })
  assert.equal(results.length, 1)
  assert.equal(results[0].provider, 'kouzu')
  assert.equal(results[0].id, 'R-hYM3BqTbA')
  assert.equal(results[0].format, 'FLAC')
  assert.equal(results[0].quality, 'LOSSLESS')
  assert.equal(results[0].url, 'https://data.kouzu.in/api/v1/stream/lossless?id=R-hYM3BqTbA')
  assert.match(queuedUrl || '', /\/api\/v1\/stream\/add\?id=R-hYM3BqTbA/)
})

test('resolveStream returns FLAC URL, measures STREAMINFO, and fetchStream fails over across CDN mirrors', async () => {
  kouzu.clearCache()
  const flacHeader = buildFlacHeader({ sampleRate: 44100, channels: 2, bitDepth: 16 })
  const seen = []
  const fetchImpl = async (url, init = {}) => {
    const href = String(url)
    seen.push({ href, headers: init.headers || {} })
    if (href.startsWith('https://data.kouzu.in/api/v1/stream?id=R-hYM3BqTbA')) {
      assert.equal(init.headers['X-API-Key'], 'muzo_live_test_key')
      return new Response(JSON.stringify({
        id: 'R-hYM3BqTbA',
        available: { lossless: true, m4a: true },
        losslessUrl: 'https://mirror1.workers.dev/muzo/cnd/flac/lossless/R-hYM3BqTbA?exp=4102444800&sig=abc',
        losslessUrls: [
          'https://mirror1.workers.dev/muzo/cnd/flac/lossless/R-hYM3BqTbA?exp=4102444800&sig=abc',
          'https://mirror2.workers.dev/muzo/cnd/flac/lossless/R-hYM3BqTbA?exp=4102444800&sig=abc',
        ],
        m4aUrl: 'https://mirror1.workers.dev/muzo/cnd/m4a/stream/R-hYM3BqTbA?exp=4102444800&sig=def',
      }), { status: 200, headers: { 'content-type': 'application/json' } })
    }
    if (href.startsWith('https://mirror1.workers.dev/') && init.headers?.Range === 'bytes=0-63') {
      return new Response(flacHeader, { status: 206, headers: { 'content-type': 'audio/flac' } })
    }
    if (href.startsWith('https://mirror1.workers.dev/')) {
      return new Response('mirror down', { status: 502 })
    }
    if (href.startsWith('https://mirror2.workers.dev/')) {
      return new Response(flacHeader, { status: 200, headers: { 'content-type': 'audio/flac' } })
    }
    return new Response('not found', { status: 404 })
  }

  const resolved = await kouzu.resolveStream('R-hYM3BqTbA', { apiKey: 'muzo_live_test_key', fetchImpl })
  assert.equal(resolved.mime, 'audio/flac')
  assert.deepEqual(resolved.quality, { codec: 'flac', lossless: 1, bit_depth: 16, sample_rate: 44100, bitrate: null })
  assert.equal(resolved.fallbackUrls.length, 1)

  const fetched = await sources.fetchStream('kouzu', 'R-hYM3BqTbA', { kouzuApiKey: 'muzo_live_test_key', fetchImpl })
  assert.equal(fetched.res.status, 200)
  assert.equal(fetched.mime, 'audio/flac')
  assert.equal(fetched.quality.bit_depth, 16)
  assert.equal(fetched.quality.sample_rate, 44100)
  assert.ok(seen.some(s => s.href.startsWith('https://mirror2.workers.dev/')))
})

test('resolveStream falls back to 320 kbps M4A in saver mode and requires an API key', async () => {
  kouzu.clearCache()
  await assert.rejects(() => kouzu.resolveStream('R-hYM3BqTbA', { apiKey: '' }), /API key/)

  const fetchImpl = async () => new Response(JSON.stringify({
    id: 'R-hYM3BqTbA',
    available: { lossless: true, m4a: true },
    losslessUrl: 'https://mirror1.workers.dev/muzo/cnd/flac/lossless/R-hYM3BqTbA',
    m4aUrl: 'https://mirror1.workers.dev/muzo/cnd/m4a/stream/R-hYM3BqTbA',
  }), { status: 200 })

  const saver = await kouzu.resolveStream('R-hYM3BqTbA', { apiKey: 'muzo_live_test_key', quality: 'saver', fetchImpl, probeHeader: false })
  assert.equal(saver.mime, 'audio/mp4')
  assert.deepEqual(saver.quality, { codec: 'aac', lossless: 0, bit_depth: null, sample_rate: null, bitrate: 320 })
})

test('checkApiKey parses usage quota cleanly', async () => {
  const result = await kouzu.checkApiKey('muzo_live_test_key', {
    fetchImpl: async () => new Response(JSON.stringify({
      status: 'ok',
      usageToday: 12,
      dailyLimit: 200,
      remainingToday: 188,
      streamLimit: 'unlimited',
    }), { status: 200 }),
  })
  assert.equal(result.ok, true)
  assert.equal(result.remainingToday, 188)
  assert.equal(result.dailyLimit, 200)
})
