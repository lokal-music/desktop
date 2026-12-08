import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const {
  albumNameOf,
  albumArtistOf,
  yearOf,
  genreOf,
  mergeTrackFields,
  fillMissingTrackFields,
  trackOf,
} = require('../electron/mornye/packages')
const { enrichMissingSearchMetadata, lookupTrackMetadata } = require('../electron/mornye/catalogueMetadata')
const { mergePackageDownloadTags } = require('../electron/download/manager')
const { knownTagsOf } = require('../electron/download/postprocess')

test('metadata extractors handle nested album objects, arrays, and alternate field names', () => {
  const raw = {
    id: 'B012345678',
    name: 'Periódico de Ayer',
    artists: ['Héctor Lavoe'],
    album: {
      id: 'B0ALBUM001',
      title: 'De Ti Depende',
      albumArtist: 'Héctor Lavoe',
      releaseDate: '1976-01-01',
      genres: ['Salsa', 'Latin'],
    },
    trackNumber: 2,
    discNumber: 1,
  }
  assert.equal(albumNameOf(raw), 'De Ti Depende')
  assert.equal(albumArtistOf(raw), 'Héctor Lavoe')
  assert.equal(yearOf(raw), 1976)
  assert.equal(genreOf(raw), 'Salsa')

  const mapped = trackOf(raw, 'a-1234567890')
  assert.equal(mapped.album, 'De Ti Depende')
  assert.equal(mapped.album_artist, 'Héctor Lavoe')
  assert.equal(mapped.year, 1976)
  assert.equal(mapped.genre, 'Salsa')
  assert.equal(mapped.track_num, 2)
  assert.equal(mapped.disc_num, 1)
})

test('mergeTrackFields and fillMissingTrackFields never overwrite resolved metadata with empty or placeholder values', () => {
  const base = {
    id: 'B012345678',
    name: 'Song',
    album: 'Real Album',
    album_name: 'Real Album',
    album_artist: 'Main Artist',
    year: 2024,
    track_number: 5,
  }
  const incoming = {
    album: 'Unknown Album',
    album_name: '',
    album_artist: '   ',
    year: 0,
    track_number: null,
    genre: 'Electronic',
  }
  const merged = mergeTrackFields(base, incoming)
  assert.equal(merged.album, 'Real Album')
  assert.equal(merged.album_name, 'Real Album')
  assert.equal(merged.album_artist, 'Main Artist')
  assert.equal(merged.year, 2024)
  assert.equal(merged.track_number, 5)
  assert.equal(merged.genre, 'Electronic')
})

test('mergePackageDownloadTags preserves album_artist, year, track, disc, genre when existing has undefined fields', () => {
  const merged = mergePackageDownloadTags(
    {
      name: 'Track',
      artists: ['Artist'],
      album_name: 'Resolved Album',
      album_artist: 'Album Owner',
      release_date: '2023-06-15',
      track_number: 4,
      disc_number: 1,
      genre: 'Jazz',
      isrc: 'USABC2300001',
    },
    {
      title: 'Track',
      artist: 'Artist',
      album: undefined,
      album_artist: undefined,
      year: undefined,
      track: undefined,
      disc: undefined,
      genre: '',
    },
  )
  assert.equal(merged.album, 'Resolved Album')
  assert.equal(merged.album_artist, 'Album Owner')
  assert.equal(merged.year, 2023)
  assert.equal(merged.track, 4)
  assert.equal(merged.disc, 1)
  assert.equal(merged.genre, 'Jazz')
  assert.equal(merged.isrc, 'USABC2300001')

  const known = knownTagsOf(merged)
  assert.equal(known.album, 'Resolved Album')
  assert.equal(known.album_artist, 'Album Owner')
  assert.equal(known.year, 2023)
  assert.equal(known.track, 4)
  assert.equal(known.disc, 1)
  assert.equal(known.genre, 'Jazz')
})

test('enrichMissingSearchMetadata backfills missing Amazon album/year/genre from iTunes catalogue', async () => {
  const fetchImpl = async () => ({
    ok: true,
    json: async () => ({
      results: [
        {
          wrapperType: 'track',
          trackName: 'Periódico de Ayer',
          artistName: 'Héctor Lavoe',
          collectionName: 'De Ti Depende',
          collectionArtistName: 'Héctor Lavoe',
          releaseDate: '1976-01-01T08:00:00Z',
          trackNumber: 2,
          discNumber: 1,
          trackCount: 8,
          primaryGenreName: 'Salsa y Tropical',
          trackTimeMillis: 411000,
        },
      ],
    }),
  })

  const rawTracks = [
    { id: 'B0TEST0001', name: 'Periódico de Ayer', artists: 'Héctor Lavoe', duration_ms: 411000 },
  ]
  const enriched = await enrichMissingSearchMetadata(rawTracks, {
    needsEnrichment: t => !albumNameOf(t) || !yearOf(t),
    merge: (t, meta) => fillMissingTrackFields(t, meta),
    fetchImpl,
  })
  assert.equal(enriched[0].album, 'De Ti Depende')
  assert.equal(enriched[0].album_artist, 'Héctor Lavoe')
  assert.equal(enriched[0].year, 1976)
  assert.equal(enriched[0].track_number, 2)
  assert.equal(enriched[0].genre, 'Salsa y Tropical')

  // Rejects mismatched artist/title so unrelated tracks never pollute metadata.
  const miss = await lookupTrackMetadata(
    { title: 'Completely Different Song', artist: 'Someone Else', durationMs: 200000 },
    { fetchImpl },
  )
  assert.equal(miss, null)
})
