// Desktop side of the ListenBrainz integration (see ../listenbrainz.js).
const { getDB } = require('./db')
const lb = require('../listenbrainz')
const lbDiscovery = require('../listenbrainzDiscovery')

/** ListenBrainz IPC for the desktop app: status, connect/disconnect, on/off, now playing, listens, discovery, radio. */
function registerListenBrainzHandlers(ipcMain) {
  ipcMain.handle('listenbrainz:status', () => lb.status(getDB()))
  ipcMain.handle('listenbrainz:connect', (_, token) => lb.connect(getDB(), token))
  ipcMain.handle('listenbrainz:disconnect', () => lb.disconnect(getDB()))
  ipcMain.handle('listenbrainz:setEnabled', (_, enabled) => {
    getDB().prepare("INSERT OR REPLACE INTO settings (key, value) VALUES ('listenbrainz_enabled', ?)").run(enabled ? '1' : '0')
    return lb.status(getDB())
  })
  ipcMain.handle('listenbrainz:nowPlaying', (_, track) => lb.nowPlaying(getDB(), track).catch(e => ({ error: e.message })))
  ipcMain.handle('listenbrainz:submit', (_, track, listenedAt) => lb.submitListen(getDB(), track, listenedAt).catch(e => ({ error: e.message })))
  ipcMain.handle('listenbrainz:discovery', (_, page, force) => {
    const s = lb.settingsOf(getDB())
    return lbDiscovery.loadListenBrainzDiscovery({ username: s.username, token: s.token, page, force: !!force }).catch(e => ({ error: e.message }))
  })
  ipcMain.handle('listenbrainz:radio', (_, artist, title, limit) => {
    const s = lb.settingsOf(getDB())
    return lbDiscovery.loadListenBrainzRadio({ artist, title, token: s.token, limit }).catch(e => ({ tracks: [], error: e.message }))
  })
  ipcMain.handle('listenbrainz:similar', (_, artist, title, mode, limit) => {
    const s = lb.settingsOf(getDB())
    return lbDiscovery.loadFreeSimilarMusic({ artist, title, mode, token: s.token, limit }).catch(e => ({ tracks: [], artists: [], error: e.message }))
  })
  // Listens queued while offline: try once shortly after start-up,
  // then keep retrying while the desktop app is running.
  setTimeout(() => {
    try {
      const db = getDB()
      lb.startQueueRetry(db)
      const s = lb.settingsOf(db)
      if (s.enabled && s.token) lb.flushQueue(db, s.token).catch(() => {})
    } catch {}
  }, 15000)
}

module.exports = { registerListenBrainzHandlers }
