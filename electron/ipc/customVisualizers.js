const fs = require('fs')
const path = require('path')
const { pathToFileURL } = require('url')

const VIDEO_EXTENSIONS = ['mp4', 'mov', 'webm', 'm4v', 'mkv', 'ogv']
const SHADER_EXTENSIONS = ['glsl', 'frag', 'fs', 'fsh', 'shader', 'hlsl', 'fx']
const SUPPORTED_EXTENSIONS = [...VIDEO_EXTENSIONS, ...SHADER_EXTENSIONS]

const VIDEO_EXT_RE = new RegExp(`\\.(${VIDEO_EXTENSIONS.join('|')})$`, 'i')
const SHADER_EXT_RE = new RegExp(`\\.(${SHADER_EXTENSIONS.join('|')})$`, 'i')
const SUPPORTED_EXT_RE = new RegExp(`\\.(${SUPPORTED_EXTENSIONS.join('|')})$`, 'i')

const MAX_FOLDER_DEPTH = 4
const MAX_FOLDER_FILES = 250
const MAX_SHADER_BYTES = 512 * 1024

function isSupportedVideoFile(filePath) {
  return typeof filePath === 'string' && VIDEO_EXT_RE.test(filePath.trim())
}

function isSupportedShaderFile(filePath) {
  return typeof filePath === 'string' && SHADER_EXT_RE.test(filePath.trim())
}

function isSupportedVisualizerFile(filePath) {
  return typeof filePath === 'string' && SUPPORTED_EXT_RE.test(filePath.trim())
}

function fileIdForPath(filePath) {
  const normalized = process.platform === 'win32'
    ? path.resolve(filePath).toLowerCase()
    : path.resolve(filePath)
  let hash = 2166136261
  for (let i = 0; i < normalized.length; i++) {
    hash ^= normalized.charCodeAt(i)
    hash = Math.imul(hash, 16777619)
  }
  return `cv_${(hash >>> 0).toString(36)}`
}

function readShaderFile(filePath) {
  try {
    const stat = fs.statSync(filePath)
    if (!stat.isFile() || stat.size <= 0 || stat.size > MAX_SHADER_BYTES) return { exists: stat.isFile(), code: '' }
    const code = fs.readFileSync(filePath, 'utf8')
    return { exists: true, code }
  } catch {
    return { exists: false, code: '' }
  }
}

function createCustomVisualizerEntry(filePath) {
  const resolved = path.resolve(String(filePath || '').trim())
  const ext = path.extname(resolved).replace(/^\./, '').toLowerCase()
  const base = path.basename(resolved, path.extname(resolved)).trim() || path.basename(resolved)
  const kind = isSupportedShaderFile(resolved) ? 'shader' : 'video'

  if (kind === 'shader') {
    const { exists, code } = readShaderFile(resolved)
    return {
      id: fileIdForPath(resolved),
      kind: 'shader',
      name: base,
      path: resolved,
      ext,
      enabled: true,
      exists,
      code,
    }
  }

  let exists = false
  try {
    exists = fs.statSync(resolved).isFile()
  } catch {
    exists = false
  }
  return {
    id: fileIdForPath(resolved),
    kind: 'video',
    name: base,
    path: resolved,
    ext,
    enabled: true,
    exists,
    fileUrl: pathToFileURL(resolved).href,
  }
}

function scanCustomVisualizerFolder(folderPath, { maxDepth = MAX_FOLDER_DEPTH, maxFiles = MAX_FOLDER_FILES } = {}) {
  const root = path.resolve(String(folderPath || '').trim())
  const found = []
  const seenDirs = new Set()

  function walk(dir, depth) {
    if (depth > maxDepth || found.length >= maxFiles) return
    let realDir = dir
    try { realDir = fs.realpathSync(dir) } catch {}
    if (seenDirs.has(realDir)) return
    seenDirs.add(realDir)

    let entries
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true })
    } catch {
      return
    }
    entries.sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' }))
    for (const entry of entries) {
      if (found.length >= maxFiles) break
      if (entry.name.startsWith('.') || entry.name === '@eaDir') continue
      const fullPath = path.join(dir, entry.name)
      if (entry.isDirectory()) {
        walk(fullPath, depth + 1)
      } else if (entry.isFile() && isSupportedVisualizerFile(fullPath)) {
        found.push(createCustomVisualizerEntry(fullPath))
      }
    }
  }

  walk(root, 0)
  return found
}

function resolveCustomVisualizers(entries) {
  if (!Array.isArray(entries)) return []
  const result = []
  for (const raw of entries) {
    const entry = typeof raw === 'string' ? { path: raw } : raw
    if (!entry || typeof entry !== 'object') continue

    const filePath = typeof entry.path === 'string' ? entry.path.trim() : ''
    if (!filePath && typeof entry.code === 'string' && entry.code.trim()) {
      result.push({
        id: typeof entry.id === 'string' && entry.id.trim() ? entry.id.trim() : `cv_glsl_${result.length}`,
        kind: 'shader',
        name: typeof entry.name === 'string' && entry.name.trim() ? entry.name.trim() : 'Custom GLSL Shader',
        path: '',
        ext: 'glsl',
        code: entry.code,
        inline: true,
        enabled: entry.enabled !== false,
        exists: true,
      })
      continue
    }

    if (!filePath || !isSupportedVisualizerFile(filePath)) continue
    const ext = path.extname(filePath).replace(/^\./, '').toLowerCase()
    const base = path.basename(filePath, path.extname(filePath)).trim() || path.basename(filePath)
    const id = typeof entry.id === 'string' && entry.id.trim() ? entry.id.trim() : fileIdForPath(filePath)
    const name = typeof entry.name === 'string' && entry.name.trim() ? entry.name.trim() : base
    const enabled = entry.enabled !== false

    if (isSupportedShaderFile(filePath)) {
      const { exists, code } = readShaderFile(filePath)
      result.push({
        id,
        kind: 'shader',
        name,
        path: filePath,
        ext,
        enabled,
        exists,
        code,
      })
      continue
    }

    let exists = false
    try {
      exists = fs.statSync(filePath).isFile()
    } catch {
      exists = false
    }
    result.push({
      id,
      kind: 'video',
      name,
      path: filePath,
      ext,
      enabled,
      exists,
      fileUrl: pathToFileURL(filePath).href,
    })
  }
  return result
}

function registerCustomVisualizerHandlers(ipcMain) {
  const { dialog, BrowserWindow } = require('electron')
  ipcMain.handle('customVisualizers:pickFiles', async (event) => {
    const parent = BrowserWindow.fromWebContents(event.sender)
    const options = {
      title: 'Add Custom Visualizers',
      properties: ['openFile', 'multiSelections'],
      filters: [
        { name: 'Custom Visualizers (Video & GLSL)', extensions: SUPPORTED_EXTENSIONS },
        { name: 'Video Visualizers', extensions: VIDEO_EXTENSIONS },
        { name: 'GLSL Shaders', extensions: SHADER_EXTENSIONS },
        { name: 'All Files', extensions: ['*'] },
      ],
    }
    const selected = parent
      ? await dialog.showOpenDialog(parent, options)
      : await dialog.showOpenDialog(options)
    if (selected.canceled || !selected.filePaths?.length) return { canceled: true, items: [] }
    const items = selected.filePaths
      .filter(isSupportedVisualizerFile)
      .map(createCustomVisualizerEntry)
    return { canceled: false, items }
  })

  ipcMain.handle('customVisualizers:pickFolder', async (event) => {
    const parent = BrowserWindow.fromWebContents(event.sender)
    const options = {
      title: 'Add Custom Visualizers Folder',
      properties: ['openDirectory'],
    }
    const selected = parent
      ? await dialog.showOpenDialog(parent, options)
      : await dialog.showOpenDialog(options)
    if (selected.canceled || !selected.filePaths?.[0]) return { canceled: true, folder: '', items: [] }
    const folder = selected.filePaths[0]
    const items = scanCustomVisualizerFolder(folder)
    return { canceled: false, folder, items }
  })

  ipcMain.handle('customVisualizers:resolve', (_, entries) => resolveCustomVisualizers(entries))
}

module.exports = {
  VIDEO_EXTENSIONS,
  SHADER_EXTENSIONS,
  SUPPORTED_EXTENSIONS,
  isSupportedVideoFile,
  isSupportedShaderFile,
  isSupportedVisualizerFile,
  createCustomVisualizerEntry,
  scanCustomVisualizerFolder,
  resolveCustomVisualizers,
  registerCustomVisualizerHandlers,
}
