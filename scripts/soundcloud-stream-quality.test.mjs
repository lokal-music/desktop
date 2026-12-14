import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const sc = require('../electron/online/soundcloud')

test('upgradeSoundCloudArtwork promotes 100x100 -large and -t300x300 covers to -t500x500', () => {
  assert.equal(
    sc.upgradeSoundCloudArtwork('https://i1.sndcdn.com/artworks-abc123-large.jpg'),
    'https://i1.sndcdn.com/artworks-abc123-t500x500.jpg',
  )
  assert.equal(
    sc.upgradeSoundCloudArtwork('https://i1.sndcdn.com/artworks-abc123-t300x300.png'),
    'https://i1.sndcdn.com/artworks-abc123-t500x500.png',
  )
  assert.equal(
    sc.upgradeSoundCloudArtwork('https://i1.sndcdn.com/artworks-abc123-original.jpg'),
    'https://i1.sndcdn.com/artworks-abc123-original.jpg',
  )
})

test('mapEntry prefers original/t500x500 thumbnail and upgrades bare -large thumbnails', () => {
  const withOriginal = sc.mapEntry({
    id: '123456',
    title: 'Night Drive',
    uploader: 'Artist',
    duration: 210,
    thumbnails: [
      { id: 'large', url: 'https://i1.sndcdn.com/artworks-xyz-large.jpg' },
      { id: 't500x500', url: 'https://i1.sndcdn.com/artworks-xyz-t500x500.jpg' },
      { id: 'original', url: 'https://i1.sndcdn.com/artworks-xyz-original.jpg' },
    ],
  })
  assert.equal(withOriginal.thumbnail, 'https://i1.sndcdn.com/artworks-xyz-original.jpg')

  const flatOnly = sc.mapEntry({
    id: '654321',
    title: 'Flat Result',
    uploader: 'Artist',
    duration: 180,
    thumbnail: 'https://i1.sndcdn.com/artworks-flat-large.jpg',
  })
  assert.equal(flatOnly.thumbnail, 'https://i1.sndcdn.com/artworks-flat-t500x500.jpg')
})

test('qualityOfStream extracts honest codec, bitrate, and sample rate for SoundCloud streams', () => {
  assert.deepEqual(
    sc.qualityOfStream({ format_id: 'hls_aac_160k', acodec: 'mp4a.40.2', ext: 'm4a', abr: 160.2, asr: 44100 }),
    { codec: 'aac', lossless: 0, bit_depth: null, sample_rate: 44100, bitrate: 160 },
  )
  assert.deepEqual(
    sc.qualityOfStream({ format_id: 'http_mp3_1_0', acodec: 'mp3', ext: 'mp3' }),
    { codec: 'mp3', lossless: 0, bit_depth: null, sample_rate: null, bitrate: 128 },
  )
  assert.deepEqual(
    sc.qualityOfStream({ format_id: 'hls_aac_96k', ext: 'm4a' }),
    { codec: 'aac', lossless: 0, bit_depth: null, sample_rate: null, bitrate: 96 },
  )
  assert.deepEqual(
    sc.qualityOfStream({ format_id: 'hls_opus_0_0', acodec: 'opus', ext: 'opus' }),
    { codec: 'opus', lossless: 0, bit_depth: null, sample_rate: null, bitrate: 64 },
  )
})
