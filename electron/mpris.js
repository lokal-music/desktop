// Linux MPRIS2 (org.mpris.MediaPlayer2) D-Bus service.
//
// Chromium's built-in Linux MPRIS support ignores app identity/DesktopEntry,
// omits album art (mpris:artUrl), lacks Raise/Shuffle/LoopStatus/Volume, and
// registers as an anonymous org.mpris.MediaPlayer2.chromium.instance<PID>
// service. On Linux we therefore disable Chromium's duplicate MediaSession
// D-Bus service and expose a full MPRIS 2.2 service on the session bus under
// org.mpris.MediaPlayer2.lokal so GNOME Shell, KDE Plasma, Waybar, playerctl,
// and hardware media keys integrate cleanly with Lokal.

const fs = require('fs')
const path = require('path')
const { pathToFileURL } = require('url')

const MPRIS_OBJECT_PATH = '/org/mpris/MediaPlayer2'
const MPRIS_ROOT_IFACE = 'org.mpris.MediaPlayer2'
const MPRIS_PLAYER_IFACE = 'org.mpris.MediaPlayer2.Player'
const MPRIS_BUS_NAME = 'org.mpris.MediaPlayer2.lokal'
const DESKTOP_ENTRY = 'lokal-music'
const IDENTITY = 'Lokal'
const DBUS_NAME_FLAG_DO_NOT_QUEUE = 0x4
const DBUS_REQUEST_NAME_REPLY_PRIMARY_OWNER = 1
const DBUS_REQUEST_NAME_REPLY_ALREADY_OWNER = 4

const SUPPORTED_URI_SCHEMES = ['file']
const SUPPORTED_MIME_TYPES = [
  'audio/mpeg',
  'audio/flac',
  'audio/ogg',
  'audio/wav',
  'audio/mp4',
  'audio/aac',
  'audio/opus',
]

// On Linux, disable Chromium's built-in HardwareMediaKeyHandling and
// MediaSessionService so it does not register a duplicate anonymous
// org.mpris.MediaPlayer2.chromium.instance<PID> player alongside Lokal's own
// MPRIS2 service. Windows (SMTC) and macOS (Now Playing) keep Chromium's
// native integration untouched.
function configureMprisIdentity(app, platform = process.platform) {
  if (platform !== 'linux') return false
  app.commandLine.appendSwitch('disable-features', 'HardwareMediaKeyHandling,MediaSessionService')
  return true
}

function clamp(value, min, max) {
  const num = Number(value)
  if (!Number.isFinite(num)) return min
  return Math.max(min, Math.min(max, num))
}

function secondsToMicros(seconds) {
  const num = Number(seconds)
  if (!Number.isFinite(num) || num <= 0) return 0n
  return BigInt(Math.round(num * 1_000_000))
}

function buildTrackObjectPath(trackId) {
  const safe = String(trackId ?? '')
    .replace(/[^A-Za-z0-9_]/g, '_')
    .replace(/^_+/, '')
    .slice(0, 128)
  return `/org/mpris/MediaPlayer2/lokal/track/${safe || 'unknown'}`
}

function repeatToLoopStatus(repeat) {
  if (repeat === 'one') return 'Track'
  if (repeat === 'all') return 'Playlist'
  return 'None'
}

function loopStatusToRepeat(loopStatus) {
  if (loopStatus === 'Track') return 'one'
  if (loopStatus === 'Playlist') return 'all'
  if (loopStatus === 'None') return 'none'
  return null
}

function resolveArtUrl(track, fileExists = fs.existsSync) {
  if (!track || typeof track !== 'object') return ''
  const localPath = typeof track.artworkPath === 'string' && track.artworkPath.trim()
    ? track.artworkPath.trim()
    : (typeof track.artwork_path === 'string' ? track.artwork_path.trim() : '')
  if (localPath) {
    if (localPath.startsWith('file://')) return localPath
    if (path.isAbsolute(localPath)) {
      try {
        if (fileExists(localPath)) return pathToFileURL(localPath).href
      } catch {}
    }
  }
  const remoteUrl = typeof track.artworkUrl === 'string' && track.artworkUrl.trim()
    ? track.artworkUrl.trim()
    : (typeof track.artwork_url === 'string' ? track.artwork_url.trim() : '')
  if (/^(https?|file):\/\//i.test(remoteUrl)) return remoteUrl
  return ''
}

function normalizeArtists(artist) {
  if (Array.isArray(artist)) {
    return artist.map(a => String(a || '').trim()).filter(Boolean)
  }
  const str = String(artist || '').trim()
  return str ? [str] : []
}

function buildMetadata(track, durationSec, Variant, fileExists = fs.existsSync) {
  if (!track || typeof track !== 'object') {
    return { metadata: {}, signature: '', trackPath: null, lengthMicros: 0n }
  }
  const trackPath = buildTrackObjectPath(track.id)
  const effectiveDuration = Number.isFinite(Number(durationSec)) && Number(durationSec) > 0
    ? Number(durationSec)
    : (Number.isFinite(Number(track.duration)) && Number(track.duration) > 0 ? Number(track.duration) : 0)
  const lengthMicros = secondsToMicros(effectiveDuration)
  const title = String(track.title || '')
  const artists = normalizeArtists(track.artist)
  const album = String(track.album || '')
  const artUrl = resolveArtUrl(track, fileExists)

  const metadata = {
    'mpris:trackid': new Variant('o', trackPath),
    'xesam:title': new Variant('s', title),
    'xesam:artist': new Variant('as', artists),
    'xesam:album': new Variant('s', album),
  }
  if (lengthMicros > 0n) {
    metadata['mpris:length'] = new Variant('x', lengthMicros)
  }
  if (artUrl) {
    metadata['mpris:artUrl'] = new Variant('s', artUrl)
  }

  const signature = JSON.stringify({
    trackPath,
    length: lengthMicros.toString(),
    title,
    artists,
    album,
    artUrl,
  })
  return { metadata, signature, trackPath, lengthMicros }
}

function createMprisService(options = {}) {
  const {
    platform = process.platform,
    busAddress = undefined,
    busName = MPRIS_BUS_NAME,
    onCommand = () => {},
    onRaise = () => {},
    onQuit = () => {},
    fileExists = fs.existsSync,
    now = () => Date.now(),
    log = console,
  } = options

  let bus = null
  let rootReg = null
  let playerReg = null
  let playerIface = null
  let VariantCtor = null
  let ownedName = null
  let started = false
  let stopped = false
  let pendingState = null

  const state = {
    playbackStatus: 'Stopped',
    loopStatus: 'None',
    shuffle: false,
    volume: 0.8,
    hasTrack: false,
    isStation: false,
    canGoNext: false,
    canGoPrevious: false,
    canPlay: false,
    canPause: false,
    canSeek: false,
    progressSec: 0,
    positionAt: now(),
    durationSec: 0,
    trackId: null,
    trackPath: null,
    lengthMicros: 0n,
    metadata: {},
    metadataSignature: '',
  }

  function getPositionSec() {
    if (!state.hasTrack || state.playbackStatus === 'Stopped') return 0
    let pos = state.progressSec
    if (state.playbackStatus === 'Playing') {
      const elapsed = Math.max(0, (now() - state.positionAt) / 1000)
      pos += elapsed
    }
    if (state.durationSec > 0) {
      return clamp(pos, 0, state.durationSec)
    }
    return Math.max(0, pos)
  }

  function getPositionMicros() {
    return secondsToMicros(getPositionSec())
  }

  function safeCommand(command) {
    try {
      onCommand(command)
    } catch (e) {
      log.warn?.('[mpris] command handler failed:', e?.message || e)
    }
  }

  function emitSeeked(positionMicros) {
    if (!started || stopped || !playerIface) return
    try {
      playerIface.emit.Seeked(positionMicros)
    } catch (e) {
      log.warn?.('[mpris] emit Seeked failed:', e?.message || e)
    }
  }

  function emitPlayerChanges(changed) {
    if (!started || stopped || !bus || !Object.keys(changed).length) return
    try {
      bus.emitPropertiesChanged(MPRIS_OBJECT_PATH, MPRIS_PLAYER_IFACE, changed, [])
    } catch (e) {
      log.warn?.('[mpris] emitPropertiesChanged failed:', e?.message || e)
    }
  }

  function updateState(next = {}) {
    if (!next || typeof next !== 'object') return
    if (!started) {
      pendingState = next
      return
    }

    const track = next.currentTrack && typeof next.currentTrack === 'object' ? next.currentTrack : null
    const hasTrack = Boolean(track)
    const isPlaying = hasTrack && Boolean(next.isPlaying)
    const isStation = Boolean(track?.isStation)
    const playbackStatus = !hasTrack ? 'Stopped' : (isPlaying ? 'Playing' : 'Paused')
    const loopStatus = repeatToLoopStatus(next.repeat)
    const shuffle = Boolean(next.shuffle)
    const volume = clamp(next.volume ?? state.volume, 0, 1)
    const rawDuration = Number(next.duration)
    const trackDuration = Number(track?.duration)
    const durationSec = Number.isFinite(rawDuration) && rawDuration > 0
      ? rawDuration
      : (Number.isFinite(trackDuration) && trackDuration > 0 ? trackDuration : 0)
    const queueLen = Array.isArray(next.queue) ? next.queue.length : 0
    const canGoNext = hasTrack || queueLen > 0
    const canGoPrevious = hasTrack || queueLen > 0
    const canPlay = hasTrack
    const canPause = hasTrack
    const canSeek = hasTrack && durationSec > 0 && !isStation

    const incomingProgress = clamp(next.progress ?? 0, 0, durationSec > 0 ? durationSec : Number.MAX_SAFE_INTEGER)
    const incomingPositionAt = Number.isFinite(Number(next.positionAt)) ? Number(next.positionAt) : now()
    const sameTrack = hasTrack && state.trackId !== null && String(track.id) === String(state.trackId)
    const expectedPosSec = sameTrack ? getPositionSec() : incomingProgress
    const seeked = sameTrack && Math.abs(incomingProgress - expectedPosSec) > 1.5

    const changed = {}
    if (playbackStatus !== state.playbackStatus) {
      state.playbackStatus = playbackStatus
      changed.PlaybackStatus = playbackStatus
    }
    if (loopStatus !== state.loopStatus) {
      state.loopStatus = loopStatus
      changed.LoopStatus = loopStatus
    }
    if (shuffle !== state.shuffle) {
      state.shuffle = shuffle
      changed.Shuffle = shuffle
    }
    if (Math.abs(volume - state.volume) > 0.001) {
      state.volume = volume
      changed.Volume = volume
    }
    if (canGoNext !== state.canGoNext) {
      state.canGoNext = canGoNext
      changed.CanGoNext = canGoNext
    }
    if (canGoPrevious !== state.canGoPrevious) {
      state.canGoPrevious = canGoPrevious
      changed.CanGoPrevious = canGoPrevious
    }
    if (canPlay !== state.canPlay) {
      state.canPlay = canPlay
      changed.CanPlay = canPlay
    }
    if (canPause !== state.canPause) {
      state.canPause = canPause
      changed.CanPause = canPause
    }
    if (canSeek !== state.canSeek) {
      state.canSeek = canSeek
      changed.CanSeek = canSeek
    }

    state.hasTrack = hasTrack
    state.isStation = isStation
    state.durationSec = durationSec
    state.progressSec = hasTrack ? incomingProgress : 0
    state.positionAt = incomingPositionAt
    state.trackId = hasTrack ? track.id : null

    if (VariantCtor) {
      const built = buildMetadata(track, durationSec, VariantCtor, fileExists)
      state.trackPath = built.trackPath
      state.lengthMicros = built.lengthMicros
      if (built.signature !== state.metadataSignature) {
        state.metadata = built.metadata
        state.metadataSignature = built.signature
        changed.Metadata = built.metadata
      }
    }

    emitPlayerChanges(changed)
    if (seeked) {
      emitSeeked(secondsToMicros(incomingProgress))
    }
  }

  async function start() {
    if (platform !== 'linux' || started || stopped) return false
    if (!busAddress && !process.env.DBUS_SESSION_BUS_ADDRESS) {
      log.info?.('[mpris] DBUS_SESSION_BUS_ADDRESS not set; MPRIS disabled')
      return false
    }

    let dbus
    try {
      dbus = require('dbus-native')
    } catch (e) {
      log.warn?.('[mpris] dbus-native unavailable:', e?.message || e)
      return false
    }

    VariantCtor = dbus.Variant
    const { defineInterface } = dbus

    try {
      bus = dbus.sessionBus(busAddress ? { busAddress } : {})
    } catch (e) {
      log.warn?.('[mpris] failed to connect to D-Bus session bus:', e?.message || e)
      return false
    }

    bus.connection?.on?.('error', (err) => {
      log.warn?.('[mpris] D-Bus connection error:', err?.message || err)
    })

    const rootIface = defineInterface({
      name: MPRIS_ROOT_IFACE,
      methods: {
        Raise: {
          handler: () => {
            try { onRaise() } catch (e) { log.warn?.('[mpris] Raise failed:', e?.message || e) }
          },
        },
        Quit: {
          handler: () => {
            try { onQuit() } catch (e) { log.warn?.('[mpris] Quit failed:', e?.message || e) }
          },
        },
      },
      properties: {
        CanQuit: { type: 'b', access: 'read', get: () => true },
        CanRaise: { type: 'b', access: 'read', get: () => true },
        HasTrackList: { type: 'b', access: 'read', get: () => false },
        Identity: { type: 's', access: 'read', get: () => IDENTITY },
        DesktopEntry: { type: 's', access: 'read', get: () => DESKTOP_ENTRY },
        SupportedUriSchemes: { type: 'as', access: 'read', get: () => SUPPORTED_URI_SCHEMES },
        SupportedMimeTypes: { type: 'as', access: 'read', get: () => SUPPORTED_MIME_TYPES },
      },
    })

    playerIface = defineInterface({
      name: MPRIS_PLAYER_IFACE,
      methods: {
        Next: { handler: () => safeCommand({ action: 'next' }) },
        Previous: { handler: () => safeCommand({ action: 'prev' }) },
        Pause: { handler: () => safeCommand({ action: 'pause' }) },
        PlayPause: { handler: () => safeCommand({ action: 'togglePlay' }) },
        Stop: { handler: () => safeCommand({ action: 'stop' }) },
        Play: { handler: () => safeCommand({ action: 'play' }) },
        Seek: {
          in: { Offset: 'x' },
          handler: ({ Offset }) => {
            if (!state.canSeek) return
            const deltaSec = Number(Offset) / 1_000_000
            if (!Number.isFinite(deltaSec)) return
            const currentSec = getPositionSec()
            const targetSec = clamp(currentSec + deltaSec, 0, state.durationSec)
            state.progressSec = targetSec
            state.positionAt = now()
            emitSeeked(secondsToMicros(targetSec))
            safeCommand({ action: 'seek', value: targetSec })
          },
        },
        SetPosition: {
          in: { TrackId: 'o', Position: 'x' },
          handler: ({ TrackId, Position }) => {
            if (!state.canSeek || !state.trackPath || TrackId !== state.trackPath) return
            const posBig = BigInt(Position)
            if (posBig < 0n || (state.lengthMicros > 0n && posBig > state.lengthMicros)) return
            const targetSec = clamp(Number(posBig) / 1_000_000, 0, state.durationSec)
            state.progressSec = targetSec
            state.positionAt = now()
            emitSeeked(secondsToMicros(targetSec))
            safeCommand({ action: 'seek', value: targetSec })
          },
        },
        OpenUri: {
          in: { Uri: 's' },
          handler: () => {},
        },
      },
      properties: {
        PlaybackStatus: { type: 's', access: 'read', get: () => state.playbackStatus },
        LoopStatus: {
          type: 's',
          access: 'readwrite',
          get: () => state.loopStatus,
          set: (value) => {
            const repeat = loopStatusToRepeat(value)
            if (!repeat) return
            state.loopStatus = value
            safeCommand({ action: 'setRepeat', value: repeat })
          },
        },
        Rate: {
          type: 'd',
          access: 'readwrite',
          get: () => 1.0,
          set: () => {},
        },
        Shuffle: {
          type: 'b',
          access: 'readwrite',
          get: () => state.shuffle,
          set: (value) => {
            const nextShuffle = Boolean(value)
            state.shuffle = nextShuffle
            safeCommand({ action: 'setShuffle', value: nextShuffle })
          },
        },
        Metadata: { type: 'a{sv}', access: 'read', get: () => state.metadata },
        Volume: {
          type: 'd',
          access: 'readwrite',
          get: () => state.volume,
          set: (value) => {
            const nextVolume = clamp(value, 0, 1)
            state.volume = nextVolume
            safeCommand({ action: 'volume', value: nextVolume })
          },
        },
        Position: { type: 'x', access: 'read', get: () => getPositionMicros() },
        MinimumRate: { type: 'd', access: 'read', get: () => 1.0 },
        MaximumRate: { type: 'd', access: 'read', get: () => 1.0 },
        CanGoNext: { type: 'b', access: 'read', get: () => state.canGoNext },
        CanGoPrevious: { type: 'b', access: 'read', get: () => state.canGoPrevious },
        CanPlay: { type: 'b', access: 'read', get: () => state.canPlay },
        CanPause: { type: 'b', access: 'read', get: () => state.canPause },
        CanSeek: { type: 'b', access: 'read', get: () => state.canSeek },
        CanControl: { type: 'b', access: 'read', get: () => true },
      },
      signals: {
        Seeked: { args: { Position: 'x' } },
      },
    })

    try {
      rootReg = await bus.export(MPRIS_OBJECT_PATH, rootIface)
      playerReg = await bus.export(MPRIS_OBJECT_PATH, playerIface)

      let reply = await bus.requestName(busName, DBUS_NAME_FLAG_DO_NOT_QUEUE)
      if (reply === DBUS_REQUEST_NAME_REPLY_PRIMARY_OWNER || reply === DBUS_REQUEST_NAME_REPLY_ALREADY_OWNER) {
        ownedName = busName
      } else {
        const fallbackName = `${busName}.instance${process.pid}`
        reply = await bus.requestName(fallbackName, DBUS_NAME_FLAG_DO_NOT_QUEUE)
        if (reply === DBUS_REQUEST_NAME_REPLY_PRIMARY_OWNER || reply === DBUS_REQUEST_NAME_REPLY_ALREADY_OWNER) {
          ownedName = fallbackName
        }
      }

      if (!ownedName) {
        throw new Error(`could not acquire MPRIS bus name ${busName}`)
      }

      started = true
      log.info?.(`[mpris] registered D-Bus service ${ownedName}`)
      if (pendingState) {
        const queued = pendingState
        pendingState = null
        updateState(queued)
      }
      return true
    } catch (e) {
      log.warn?.('[mpris] failed to start MPRIS service:', e?.message || e)
      await stop()
      return false
    }
  }

  async function stop() {
    stopped = true
    started = false
    try { await playerReg?.remove?.() } catch {}
    try { await rootReg?.remove?.() } catch {}
    playerReg = null
    rootReg = null
    playerIface = null
    ownedName = null
    try { bus?.connection?.end?.() } catch {}
    bus = null
  }

  return {
    start,
    stop,
    updateState,
    getOwnedName: () => ownedName,
    isStarted: () => started,
  }
}

let activeService = null

function startMprisService({ getMainWindow, app, onCommand, log } = {}) {
  if (process.platform !== 'linux') return Promise.resolve(false)
  if (activeService) return Promise.resolve(activeService.isStarted())

  activeService = createMprisService({
    onCommand: (command) => {
      if (typeof onCommand === 'function') {
        onCommand(command)
        return
      }
      const win = typeof getMainWindow === 'function' ? getMainWindow() : null
      if (win && !win.isDestroyed()) {
        win.webContents.send('remote:command', command)
      }
    },
    onRaise: () => {
      const win = typeof getMainWindow === 'function' ? getMainWindow() : null
      if (!win || win.isDestroyed()) return
      if (win.isMinimized()) win.restore()
      win.show()
      win.focus()
    },
    onQuit: () => {
      app?.quit?.()
    },
    log: log || console,
  })
  return activeService.start()
}

function updateMprisState(state) {
  if (!activeService) return
  activeService.updateState(state)
}

function stopMprisService() {
  if (!activeService) return Promise.resolve()
  const svc = activeService
  activeService = null
  return svc.stop()
}

module.exports = {
  MPRIS_OBJECT_PATH,
  MPRIS_ROOT_IFACE,
  MPRIS_PLAYER_IFACE,
  MPRIS_BUS_NAME,
  DESKTOP_ENTRY,
  IDENTITY,
  configureMprisIdentity,
  buildTrackObjectPath,
  repeatToLoopStatus,
  loopStatusToRepeat,
  resolveArtUrl,
  buildMetadata,
  createMprisService,
  startMprisService,
  updateMprisState,
  stopMprisService,
}
