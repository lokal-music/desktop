import assert from 'node:assert/strict'
import { existsSync, readFileSync } from 'node:fs'
import { resolve, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'
import test from 'node:test'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const read = (rel) => readFileSync(resolve(root, rel), 'utf8')

test('Cal Sans Variable Full font and OFL license are bundled across desktop surfaces', () => {
  for (const rel of [
    'src/assets/fonts/CalSansVF.woff2',
    'src/assets/fonts/CalSans-OFL.txt',
    'public/fonts/CalSansVF.woff2',
    'public/fonts/CalSans-OFL.txt',
    'receiver/CalSansVF.woff2',
    'receiver/CalSans-OFL.txt',
  ]) {
    assert.ok(existsSync(resolve(root, rel)), `Missing bundled font asset: ${rel}`)
  }

  const indexCss = read('src/index.css')
  assert.match(indexCss, /font-family:\s*"Cal Sans"/)
  assert.match(indexCss, /CalSansVF\.woff2/)
  assert.match(indexCss, /font-family:\s*'Cal Sans'/)
  assert.match(indexCss, /font-optical-sizing:\s*auto/)
  assert.doesNotMatch(indexCss, /'DM Sans'/)

  const indexHtml = read('index.html')
  assert.doesNotMatch(indexHtml, /DM\+Sans/)

  const mainJsx = read('src/main.jsx')
  assert.match(mainJsx, /"Cal Sans"/)
  assert.doesNotMatch(mainJsx, /"DM Sans"/)

  const shareCard = read('src/shareCard.js')
  assert.match(shareCard, /"Cal Sans"/)
  assert.doesNotMatch(shareCard, /"DM Sans"/)

  const remoteHtml = read('public/remote.html')
  assert.match(remoteHtml, /CalSansVF\.woff2/)
  assert.match(remoteHtml, /"Cal Sans"/)

  const receiverCss = read('receiver/receiver.css')
  assert.match(receiverCss, /CalSansVF\.woff2/)
  assert.match(receiverCss, /'Cal Sans'/)

  const receiverDeploy = read('.github/workflows/cast-receiver.yml')
  assert.match(receiverDeploy, /receiver\/CalSansVF\.woff2/)
  assert.match(receiverDeploy, /receiver\/CalSans-OFL\.txt/)

  const bannerHtml = read('.github/banner/banner.html')
  assert.match(bannerHtml, /CalSansVF\.woff2/)
  assert.match(bannerHtml, /'Cal Sans'/)
})

test('ListenBrainz and Last.fm account cards use hover info tooltips instead of red note warnings', () => {
  const providers = read('src/components/ProviderConnections.jsx')
  const lbBlock = providers.slice(
    providers.indexOf('name="ListenBrainz"'),
    providers.indexOf('name="Last.fm"'),
  )
  const lfmBlock = providers.slice(
    providers.indexOf('name="Last.fm"'),
    providers.indexOf('name="YouTube Music"'),
  )
  assert.match(lbBlock, /\binfo=/)
  assert.doesNotMatch(lbBlock, /\bnote=/)
  assert.match(lfmBlock, /\binfo=/)
  assert.doesNotMatch(lfmBlock, /\bnote=/)
  assert.match(providers, /role="tooltip"/)

  const signIn = read('src/components/ScrobblerSignIn.jsx')
  assert.doesNotMatch(signIn, /border-amber-400/)
  assert.match(signIn, /role="tooltip"/)
})
