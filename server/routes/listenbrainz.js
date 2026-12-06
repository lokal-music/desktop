// Web mode: the same ListenBrainz integration as the desktop app.
const router = require('express').Router()
const { getDB } = require('../../electron/ipc/db')
const lb = require('../../electron/listenbrainz')
const lbDiscovery = require('../../electron/listenbrainzDiscovery')

// Listens queued while offline: try once shortly after start-up, then keep
// retrying while the web server is running even when playback is idle.
setTimeout(() => {
  try {
    const db = getDB()
    lb.startQueueRetry(db)
    const s = lb.settingsOf(db)
    if (s.enabled && s.token) lb.flushQueue(db, s.token).catch(() => {})
  } catch {}
}, 15000)

router.get('/status', (req, res) => res.json(lb.status(getDB())))
router.post('/connect', async (req, res) => res.json(await lb.connect(getDB(), req.body?.token)))
router.post('/disconnect', (req, res) => res.json(lb.disconnect(getDB())))
router.post('/enabled', (req, res) => {
  getDB().prepare("INSERT OR REPLACE INTO settings (key, value) VALUES ('listenbrainz_enabled', ?)").run(req.body?.enabled ? '1' : '0')
  res.json(lb.status(getDB()))
})
router.post('/now-playing', async (req, res) => res.json(await lb.nowPlaying(getDB(), req.body?.track).catch(e => ({ error: e.message }))))
router.post('/submit', async (req, res) => res.json(await lb.submitListen(getDB(), req.body?.track, req.body?.listenedAt).catch(e => ({ error: e.message }))))
router.get('/discovery', async (req, res) => {
  const s = lb.settingsOf(getDB())
  res.json(await lbDiscovery.loadListenBrainzDiscovery({
    username: s.username,
    token: s.token,
    page: req.query?.page,
    force: req.query?.force === '1',
  }).catch(e => ({ error: e.message })))
})
router.get('/radio', async (req, res) => {
  const s = lb.settingsOf(getDB())
  res.json(await lbDiscovery.loadListenBrainzRadio({
    artist: req.query?.artist,
    title: req.query?.title,
    token: s.token,
    limit: req.query?.limit,
  }).catch(e => ({ tracks: [], error: e.message })))
})
router.get('/similar', async (req, res) => {
  const s = lb.settingsOf(getDB())
  res.json(await lbDiscovery.loadFreeSimilarMusic({
    artist: req.query?.artist,
    title: req.query?.title,
    mode: req.query?.mode || 'track',
    token: s.token,
    limit: req.query?.limit,
  }).catch(e => ({ tracks: [], artists: [], error: e.message })))
})

module.exports = router
