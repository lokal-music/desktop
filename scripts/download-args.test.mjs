import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { test } from 'node:test'

const require = createRequire(import.meta.url)
const { buildArgs, youtubeMusicPlaylistId } = require('../electron/download/args.js')

const base = {
  kind: 'single',
  url: 'https://media.example.test/song.flac',
  outputDir: '/music',
  settings: { clean_download_metadata: '1' },
  ffmpeg: 'ffmpeg',
  format: { format: 'original', quality: '320' },
}

test('addon original downloads keep the source audio and skip yt-dlp postprocessing', () => {
  const { args } = buildArgs({ ...base, addonSource: { provider: 'a-0123456789', id: 'song' } })
  assert.equal(args.includes('-x'), false)
  assert.equal(args.includes('--audio-format'), false)
  assert.equal(args.includes('--embed-thumbnail'), false)
  assert.equal(args.includes('--embed-metadata'), false)
  assert.equal(args.includes('--parse-metadata'), false)
})

test('ordinary downloads and explicitly converted addon downloads retain their format processing', () => {
  const ordinary = buildArgs(base).args
  assert.ok(ordinary.includes('-x'))
  assert.ok(ordinary.includes('--embed-thumbnail'))
  assert.ok(ordinary.includes('--parse-metadata'))

  const converted = buildArgs({
    ...base,
    format: { format: 'mp3', quality: '320' },
    addonSource: { provider: 'a-0123456789', id: 'song' },
  }).args
  assert.ok(converted.includes('-x'))
  assert.deepEqual(converted.slice(converted.indexOf('--audio-format'), converted.indexOf('--audio-quality') + 2), ['--audio-format', 'mp3', '--audio-quality', '320K'])
  assert.equal(converted.includes('--embed-thumbnail'), false)
  assert.equal(converted.includes('--parse-metadata'), false)
})

test('addon songs with identical media filenames get isolated, stable output paths', () => {
  const output = source => {
    const args = buildArgs({ ...base, addonSource: source }).args
    return args[args.indexOf('--output') + 1]
  }
  const first = { provider: 'a-0123456789', id: 'first' }
  assert.equal(output(first), output(first))
  assert.notEqual(output(first), output({ ...first, id: 'second' }))
  assert.notEqual(output(first), output({ ...first, provider: 'a-9876543210' }))
  assert.ok(output({ ...first, id: '../../escape/%(title)s' }).replace(/\\/g, '/').startsWith('/music/'))
  assert.equal(output({ ...first, id: '../../escape/%(title)s' }).includes('escape'), false)
})


test('YouTube Music playlist downloads use a batch of direct song URLs and a safe playlist folder', () => {
  const url = 'https://music.youtube.com/playlist?list=PLabc123'
  const { args } = buildArgs({
    ...base,
    kind: 'playlist',
    url,
    archivePath: '/data/archive.txt',
    batchFile: '/data/ytmusic-list.txt',
    playlistTitle: 'Night / Drive',
  })
  const output = args[args.indexOf('--output') + 1].replace(/\\/g, '/')
  assert.match(output, /^\/music\/Night _ Drive\//)
  assert.ok(args.includes('--batch-file'))
  assert.equal(args.at(-1), '/data/ytmusic-list.txt')
  assert.ok(args.includes('--no-playlist'))
  assert.equal(args.includes('--yes-playlist'), false)
  assert.equal(args.includes('--'), false)
  assert.equal(youtubeMusicPlaylistId(url), 'PLabc123')
  assert.equal(youtubeMusicPlaylistId('https://music.youtube.com/playlist?list=RDmix123'), null)
  assert.equal(youtubeMusicPlaylistId('https://youtube.com/playlist?list=PLabc123'), null)
})

test('SoundCloud downloads avoid preview formats and convert thumbnails to jpg', () => {
  const { args } = buildArgs({
    ...base,
    url: 'https://api.soundcloud.com/tracks/88335161',
  })
  assert.equal(args[args.indexOf('-f') + 1], 'bestaudio[format_id!*=preview]/bestaudio/best')
  assert.deepEqual(args.slice(args.indexOf('--convert-thumbnail'), args.indexOf('--convert-thumbnail') + 2), ['--convert-thumbnail', 'jpg'])

  const m4a = buildArgs({
    ...base,
    url: 'https://soundcloud.com/artist/track',
    format: { format: 'm4a', quality: '320' },
  }).args
  assert.equal(m4a[m4a.indexOf('-f') + 1], 'bestaudio[ext=m4a][format_id!*=preview]/bestaudio[format_id!*=preview]/bestaudio/best')
})

test('Monochrome original downloads skip yt-dlp audio extraction and metadata guessing', () => {
  const { args } = buildArgs({
    ...base,
    url: 'https://apiv2.monochrome.st/default/track/155142501534011392',
  })
  assert.equal(args.includes('-x'), false)
  assert.equal(args.includes('--embed-thumbnail'), false)
  assert.equal(args.includes('--parse-metadata'), false)
})

test('friendlyError reports SoundCloud DRM and non-YouTube errors accurately', () => {
  const { friendlyError } = require('../electron/download/manager.js')
  assert.match(
    friendlyError(['ERROR: [soundcloud] 270004842: This video is DRM protected'], 'Failed', 'https://api.soundcloud.com/tracks/270004842'),
    /DRM-protected/i,
  )
  assert.match(
    friendlyError(['ERROR: [soundcloud] 88335161: Requested format is not available'], 'Failed', 'https://api.soundcloud.com/tracks/88335161'),
    /SoundCloud refused/i,
  )
  assert.doesNotMatch(
    friendlyError(['ERROR: [soundcloud] 88335161: HTTP Error 429'], 'Failed', 'https://api.soundcloud.com/tracks/88335161'),
    /YouTube/i,
  )
})