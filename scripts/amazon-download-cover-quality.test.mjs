import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const sharp = require('sharp')
const { shouldUpgradeEmbeddedCover } = require('../electron/download/tagger')
const {
  isAmazonArtworkUrl,
  isAmazonSourceLabel,
  isAmazonAddonDownload,
} = require('../electron/download/postprocess')

const cover = async (size) => sharp({
  create: { width: size, height: size, channels: 3, background: '#336699' },
}).jpeg().toBuffer()

test('Amazon download detection matches Amazon CDN hosts and addon labels', () => {
  assert.equal(isAmazonArtworkUrl('https://m.media-amazon.com/images/I/abc._AC_SL500_.jpg'), true)
  assert.equal(isAmazonArtworkUrl('https://images-na.ssl-images-amazon.com/images/I/abc.jpg'), true)
  assert.equal(isAmazonArtworkUrl('https://e-cdns-images.dzcdn.net/images/cover/abc/1000x1000-000000-80-0-0.jpg'), false)

  assert.equal(isAmazonSourceLabel('Amazon Music'), true)
  assert.equal(isAmazonSourceLabel('amazon-new'), true)
  assert.equal(isAmazonSourceLabel('Tidal'), false)

  assert.equal(isAmazonAddonDownload(null, { name: 'Amazon (New)' }, null), true)
  assert.equal(isAmazonAddonDownload(null, { provider: 'a-1234567890' }, 'https://m.media-amazon.com/images/I/x.jpg'), true)
  assert.equal(isAmazonAddonDownload(null, { name: 'Tidal' }, 'https://resources.tidal.com/images/x/1280x1280.jpg'), false)
})

test('preferIndependent allows high-res independent cover to replace Amazon embedded thumbnail', async () => {
  const amazonThumb = await cover(500)
  const amazonMedium = await cover(640)
  const independent = await cover(1000)

  assert.equal(await shouldUpgradeEmbeddedCover(amazonThumb, independent, { preferIndependent: true }), true)
  assert.equal(await shouldUpgradeEmbeddedCover(amazonMedium, independent, { preferIndependent: true }), true)
  assert.equal(await shouldUpgradeEmbeddedCover(amazonMedium, independent, { preferIndependent: false }), false)
})
