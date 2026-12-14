import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { spawn, execFileSync, execFile } from 'node:child_process'
import { promisify } from 'node:util'
import os from 'node:os'
import path from 'node:path'
import fs from 'node:fs'

const execFileAsync = promisify(execFile)

const require = createRequire(import.meta.url)
const {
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
  createMprisService,
} = require('../electron/mpris')

function hasDbusDaemon() {
  if (process.platform !== 'linux') return false
  try {
    execFileSync('which', ['dbus-daemon'], { stdio: 'ignore' })
    return true
  } catch {
    return false
  }
}

function startSessionBus() {
  return new Promise((resolve, reject) => {
    const proc = spawn('dbus-daemon', ['--session', '--nofork', '--nopidfile', '--print-address=1'], {
      stdio: ['ignore', 'pipe', 'pipe'],
    })
    let stdout = ''
    let settled = false
    const timer = setTimeout(() => {
      if (!settled) {
        settled = true
        proc.kill('SIGKILL')
        reject(new Error('dbus-daemon timed out'))
      }
    }, 5000)

    proc.stdout.on('data', (chunk) => {
      stdout += chunk.toString('utf8')
      const line = stdout.split(/\r?\n/)[0]?.trim()
      if (line && !settled) {
        settled = true
        clearTimeout(timer)
        resolve({
          address: line,
          stop: () => new Promise((done) => {
            proc.once('exit', () => done())
            proc.kill('SIGTERM')
          }),
        })
      }
    })
    proc.once('error', (err) => {
      if (!settled) {
        settled = true
        clearTimeout(timer)
        reject(err)
      }
    })
  })
}

test('disables Chromium duplicate MediaSession MPRIS on Linux', () => {
  const calls = []
  const app = { commandLine: { appendSwitch: (...args) => calls.push(args) } }
  assert.equal(configureMprisIdentity(app, 'linux'), true)
  assert.deepEqual(calls, [['disable-features', 'HardwareMediaKeyHandling,MediaSessionService']])
})

test('does not alter Chromium media switches on Windows or macOS', () => {
  for (const platform of ['win32', 'darwin']) {
    const calls = []
    const app = { commandLine: { appendSwitch: (...args) => calls.push(args) } }
    assert.equal(configureMprisIdentity(app, platform), false)
    assert.deepEqual(calls, [])
  }
})

test('normalizes MPRIS track object paths, loop modes, and artwork URLs', () => {
  assert.equal(buildTrackObjectPath('track-123/abc.flac'), '/org/mpris/MediaPlayer2/lokal/track/track_123_abc_flac')
  assert.equal(buildTrackObjectPath(''), '/org/mpris/MediaPlayer2/lokal/track/unknown')

  assert.equal(repeatToLoopStatus('none'), 'None')
  assert.equal(repeatToLoopStatus('one'), 'Track')
  assert.equal(repeatToLoopStatus('all'), 'Playlist')
  assert.equal(loopStatusToRepeat('None'), 'none')
  assert.equal(loopStatusToRepeat('Track'), 'one')
  assert.equal(loopStatusToRepeat('Playlist'), 'all')
  assert.equal(loopStatusToRepeat('Invalid'), null)

  assert.equal(
    resolveArtUrl({ artworkPath: '/tmp/cover art.jpg' }, () => true),
    'file:///tmp/cover%20art.jpg'
  )
  assert.equal(
    resolveArtUrl({ artworkUrl: 'https://cdn.example.com/cover.png' }, () => false),
    'https://cdn.example.com/cover.png'
  )
  assert.equal(
    resolveArtUrl({ artworkUrl: 'data:image/png;base64,AAAA' }, () => false),
    ''
  )
  assert.equal(
    resolveArtUrl({ artworkUrl: 'fallback_nopfp.png' }, () => false),
    ''
  )
})

test('exposes full MPRIS2 D-Bus interfaces, metadata, controls, and signals on Linux', {
  skip: !hasDbusDaemon(),
}, async (t) => {
  const dbus = require('dbus-native')
  const daemon = await startSessionBus()
  t.after(() => daemon.stop())

  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'lokal-mpris-'))
  const coverPath = path.join(tmpDir, 'cover.jpg')
  fs.writeFileSync(coverPath, 'fake-jpeg')
  t.after(() => fs.rmSync(tmpDir, { recursive: true, force: true }))

  let fakeNow = 1_700_000_000_000
  const commands = []
  let raised = 0
  let quit = 0

  const service = createMprisService({
    platform: 'linux',
    busAddress: daemon.address,
    onCommand: (cmd) => commands.push(cmd),
    onRaise: () => { raised++ },
    onQuit: () => { quit++ },
    now: () => fakeNow,
    log: { info: () => {}, warn: () => {} },
  })
  t.after(() => service.stop())

  const ok = await service.start()
  assert.equal(ok, true)
  assert.equal(service.getOwnedName(), MPRIS_BUS_NAME)

  // Verify second instance falls back to .instance<PID> per MPRIS2 spec.
  const second = createMprisService({
    platform: 'linux',
    busAddress: daemon.address,
    log: { info: () => {}, warn: () => {} },
  })
  t.after(() => second.stop())
  assert.equal(await second.start(), true)
  assert.equal(second.getOwnedName(), `${MPRIS_BUS_NAME}.instance${process.pid}`)
  await second.stop()

  // Connect a real D-Bus client to inspect & control Lokal.
  const clientBus = dbus.sessionBus({ busAddress: daemon.address })
  t.after(() => clientBus.connection.end())

  const dbusService = clientBus.getService(MPRIS_BUS_NAME)
  const propsIface = await dbusService.getInterface(MPRIS_OBJECT_PATH, 'org.freedesktop.DBus.Properties')
  const rootIface = await dbusService.getInterface(MPRIS_OBJECT_PATH, MPRIS_ROOT_IFACE)
  const playerIface = await dbusService.getInterface(MPRIS_OBJECT_PATH, MPRIS_PLAYER_IFACE)

  const rootProps = await propsIface.GetAll(MPRIS_ROOT_IFACE)
  assert.equal(rootProps.Identity, IDENTITY)
  assert.equal(rootProps.DesktopEntry, DESKTOP_ENTRY)
  assert.equal(rootProps.CanRaise, true)
  assert.equal(rootProps.CanQuit, true)
  assert.equal(rootProps.HasTrackList, false)

  // Watch PropertiesChanged and Seeked signals.
  const propSignals = []
  propsIface.on('PropertiesChanged', (iface, changed) => {
    propSignals.push({ iface, changed })
  })
  const seekedSignals = []
  playerIface.on('Seeked', (pos) => {
    seekedSignals.push(pos)
  })

  // Update playback state with a playing track.
  service.updateState({
    isPlaying: true,
    progress: 12.5,
    positionAt: fakeNow,
    duration: 215,
    volume: 0.75,
    repeat: 'all',
    shuffle: true,
    currentTrack: {
      id: 'song-42',
      title: 'Midnight City',
      artist: 'M83',
      album: "Hurry Up, We're Dreaming",
      duration: 215,
      artworkPath: coverPath,
      isStation: false,
    },
    queue: [{ id: 'song-42' }],
  })

  // Wait a tick for signals to arrive over the socket.
  await new Promise(r => setTimeout(r, 50))

  const playerProps = await propsIface.GetAll(MPRIS_PLAYER_IFACE)
  assert.equal(playerProps.PlaybackStatus, 'Playing')
  assert.equal(playerProps.LoopStatus, 'Playlist')
  assert.equal(playerProps.Shuffle, true)
  assert.equal(playerProps.Volume, 0.75)
  assert.equal(playerProps.CanPlay, true)
  assert.equal(playerProps.CanPause, true)
  assert.equal(playerProps.CanSeek, true)
  assert.equal(playerProps.CanGoNext, true)
  assert.equal(playerProps.CanGoPrevious, true)
  assert.equal(playerProps.Metadata['mpris:trackid'], '/org/mpris/MediaPlayer2/lokal/track/song_42')
  assert.equal(playerProps.Metadata['mpris:length'], 215_000_000n)
  assert.equal(playerProps.Metadata['mpris:artUrl'], `file://${coverPath}`)
  assert.equal(playerProps.Metadata['xesam:title'], 'Midnight City')
  assert.deepEqual(playerProps.Metadata['xesam:artist'], ['M83'])
  assert.equal(playerProps.Metadata['xesam:album'], "Hurry Up, We're Dreaming")

  // Position advances with elapsed time while playing.
  fakeNow += 2000
  const posMicros = await propsIface.Get(MPRIS_PLAYER_IFACE, 'Position')
  assert.equal(posMicros, 14_500_000n)

  assert.ok(propSignals.some(s => s.iface === MPRIS_PLAYER_IFACE && s.changed.PlaybackStatus === 'Playing'))

  // Invoke transport methods and writable properties over D-Bus.
  await rootIface.Raise()
  await rootIface.Quit()
  assert.equal(raised, 1)
  assert.equal(quit, 1)

  await playerIface.PlayPause()
  await playerIface.Pause()
  await playerIface.Play()
  await playerIface.Stop()
  await playerIface.Next()
  await playerIface.Previous()
  await playerIface.Seek(5_000_000n)
  await playerIface.SetPosition('/org/mpris/MediaPlayer2/lokal/track/song_42', 60_000_000n)

  await propsIface.Set(MPRIS_PLAYER_IFACE, 'Shuffle', new dbus.Variant('b', false))
  await propsIface.Set(MPRIS_PLAYER_IFACE, 'LoopStatus', new dbus.Variant('s', 'Track'))
  await propsIface.Set(MPRIS_PLAYER_IFACE, 'Volume', new dbus.Variant('d', 0.4))

  await new Promise(r => setTimeout(r, 50))

  assert.deepEqual(commands, [
    { action: 'togglePlay' },
    { action: 'pause' },
    { action: 'play' },
    { action: 'stop' },
    { action: 'next' },
    { action: 'prev' },
    { action: 'seek', value: 19.5 },
    { action: 'seek', value: 60 },
    { action: 'setShuffle', value: false },
    { action: 'setRepeat', value: 'one' },
    { action: 'volume', value: 0.4 },
  ])
  assert.ok(seekedSignals.includes(19_500_000n))
  assert.ok(seekedSignals.includes(60_000_000n))

  // Verify GLib's gdbus (used by GNOME Shell) can introspect our exported object cleanly.
  const { stdout: gdbusOut } = await execFileAsync('gdbus', [
    'introspect', '--session',
    '--dest', MPRIS_BUS_NAME,
    '--object-path', MPRIS_OBJECT_PATH,
  ], {
    env: { ...process.env, DBUS_SESSION_BUS_ADDRESS: daemon.address },
    encoding: 'utf8',
  })
  assert.match(gdbusOut, /interface org\.mpris\.MediaPlayer2 \{/)
  assert.match(gdbusOut, /interface org\.mpris\.MediaPlayer2\.Player \{/)
  assert.match(gdbusOut, /DesktopEntry = 'lokal-music'/)
  assert.match(gdbusOut, /Identity = 'Lokal'/)
})
