export const CUSTOM_VISUALIZER_VIDEO_EXTENSIONS = ['mp4', 'mov', 'webm', 'm4v', 'mkv', 'ogv']
export const CUSTOM_VISUALIZER_SHADER_EXTENSIONS = ['glsl', 'frag', 'fs', 'fsh', 'shader', 'hlsl', 'fx']
export const CUSTOM_VISUALIZER_EXTENSIONS = [
  ...CUSTOM_VISUALIZER_VIDEO_EXTENSIONS,
  ...CUSTOM_VISUALIZER_SHADER_EXTENSIONS,
]

const VIDEO_EXT_RE = new RegExp(`\\.(${CUSTOM_VISUALIZER_VIDEO_EXTENSIONS.join('|')})$`, 'i')
const SHADER_EXT_RE = new RegExp(`\\.(${CUSTOM_VISUALIZER_SHADER_EXTENSIONS.join('|')})$`, 'i')
const SUPPORTED_EXT_RE = new RegExp(`\\.(${CUSTOM_VISUALIZER_EXTENSIONS.join('|')})$`, 'i')
const WINDOWS_PATH_RE = /^(?:[a-z]:[\\/]|\\\\)/i

export function isSupportedCustomVideoPath(filePath) {
  return typeof filePath === 'string' && VIDEO_EXT_RE.test(filePath.trim())
}

export function isSupportedCustomShaderPath(filePath) {
  return typeof filePath === 'string' && SHADER_EXT_RE.test(filePath.trim())
}

export function isSupportedCustomVisualizerPath(filePath) {
  return typeof filePath === 'string' && SUPPORTED_EXT_RE.test(filePath.trim())
}

export function customVisualizerKindFromPath(filePath) {
  if (isSupportedCustomShaderPath(filePath)) return 'shader'
  if (isSupportedCustomVideoPath(filePath)) return 'video'
  return ''
}

export function customVisualizerExtFromPath(filePath) {
  if (typeof filePath !== 'string') return ''
  const match = filePath.trim().match(SUPPORTED_EXT_RE)
  return match ? match[1].toLowerCase() : ''
}

export function customVisualizerNameFromPath(filePath) {
  const trimmed = String(filePath || '').trim()
  if (!trimmed) return 'Custom visualizer'
  const base = trimmed.split(/[\\/]/).filter(Boolean).pop() || trimmed
  const withoutExt = base.replace(/\.[^.]+$/, '').trim()
  return withoutExt || base
}

export function normalizeCustomVisualizerPathKey(filePath) {
  const trimmed = String(filePath || '').trim()
  if (!trimmed) return ''
  if (WINDOWS_PATH_RE.test(trimmed)) return trimmed.replace(/\//g, '\\').toLowerCase()
  return trimmed
}

export function customVisualizerIdForPath(filePath) {
  const key = normalizeCustomVisualizerPathKey(filePath)
  let hash = 2166136261
  for (let i = 0; i < key.length; i++) {
    hash ^= key.charCodeAt(i)
    hash = Math.imul(hash, 16777619)
  }
  return `cv_${(hash >>> 0).toString(36)}`
}

export function createInlineShaderVisualizer({ id, name, code, enabled = true } = {}) {
  const cleanCode = String(code || '').trim()
  const cleanName = String(name || '').trim() || 'Custom GLSL Shader'
  const cleanId = typeof id === 'string' && id.trim()
    ? id.trim()
    : `cv_glsl_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`
  return {
    id: cleanId,
    kind: 'shader',
    name: cleanName,
    path: '',
    ext: 'glsl',
    code: cleanCode,
    inline: true,
    enabled: enabled !== false,
    exists: true,
  }
}

export function isPlayableCustomVisualizer(item) {
  if (!item || item.enabled === false || item.exists === false) return false
  if (item.kind === 'shader') return typeof item.code === 'string' && item.code.trim().length > 0
  return typeof item.fileUrl === 'string' && item.fileUrl.length > 0
}

/**
 * Normalize saved custom visualizers (local videos, local GLSL shader files,
 * and inline GLSL shaders) from a JSON string or array.
 */
export function normalizeCustomVisualizers(value) {
  let parsed = value
  if (typeof parsed === 'string') {
    try { parsed = JSON.parse(parsed) } catch { parsed = null }
  }
  if (!Array.isArray(parsed)) return []

  const seenPaths = new Set()
  const seenIds = new Set()
  const items = []
  for (const raw of parsed) {
    const entry = typeof raw === 'string' ? { path: raw } : raw
    if (!entry || typeof entry !== 'object') continue

    const filePath = typeof entry.path === 'string' ? entry.path.trim() : ''
    const hasInlineCode = !filePath && typeof entry.code === 'string' && entry.code.trim().length > 0

    if (hasInlineCode) {
      const id = typeof entry.id === 'string' && entry.id.trim()
        ? entry.id.trim()
        : `cv_glsl_${items.length}_${entry.code.length}`
      if (seenIds.has(id)) continue
      seenIds.add(id)
      const name = typeof entry.name === 'string' && entry.name.trim()
        ? entry.name.trim()
        : 'Custom GLSL Shader'
      items.push({
        id,
        kind: 'shader',
        name,
        path: '',
        ext: 'glsl',
        code: entry.code,
        inline: true,
        enabled: entry.enabled !== false,
        exists: true,
      })
      continue
    }

    if (!filePath || !isSupportedCustomVisualizerPath(filePath)) continue
    const key = normalizeCustomVisualizerPathKey(filePath)
    if (seenPaths.has(key)) continue
    seenPaths.add(key)

    const kind = customVisualizerKindFromPath(filePath)
    const name = typeof entry.name === 'string' && entry.name.trim()
      ? entry.name.trim()
      : customVisualizerNameFromPath(filePath)
    const id = typeof entry.id === 'string' && entry.id.trim()
      ? entry.id.trim()
      : customVisualizerIdForPath(filePath)
    seenIds.add(id)

    const item = {
      id,
      kind,
      name,
      path: filePath,
      ext: customVisualizerExtFromPath(filePath),
      enabled: entry.enabled !== false,
    }
    if (typeof entry.fileUrl === 'string' && entry.fileUrl) item.fileUrl = entry.fileUrl
    if (typeof entry.code === 'string' && entry.code) item.code = entry.code
    if (typeof entry.exists === 'boolean') item.exists = entry.exists
    items.push(item)
  }
  return items
}

export function getEnabledCustomVisualizers(value) {
  return normalizeCustomVisualizers(value).filter(item => item.enabled)
}

/**
 * Merge newly imported custom visualizers into an existing list without duplicating paths or inline IDs.
 */
export function mergeCustomVisualizers(existing, incoming) {
  const current = normalizeCustomVisualizers(existing)
  const next = normalizeCustomVisualizers(incoming)
  const seenPaths = new Set(current.filter(item => item.path).map(item => normalizeCustomVisualizerPathKey(item.path)))
  const seenIds = new Set(current.map(item => item.id))
  const merged = [...current]
  for (const item of next) {
    if (item.path) {
      const key = normalizeCustomVisualizerPathKey(item.path)
      if (seenPaths.has(key)) continue
      seenPaths.add(key)
    } else if (seenIds.has(item.id)) {
      continue
    }
    seenIds.add(item.id)
    merged.push(item)
  }
  return merged
}

/**
 * Resolve the effective visualizer source.
 * Valid values: 'milkdrop' | 'custom' | 'mixed'.
 * Falls back to 'milkdrop' when 'custom' is selected without any enabled custom visualizers.
 */
export function normalizeVisualizerSource(value, hasEnabledCustom = false) {
  const raw = typeof value === 'string' ? value.trim().toLowerCase() : ''
  if (raw === 'custom') return hasEnabledCustom ? 'custom' : 'milkdrop'
  if (raw === 'mixed') return hasEnabledCustom ? 'mixed' : 'milkdrop'
  return 'milkdrop'
}

export function normalizeCustomVisualizerFit(value) {
  return value === 'contain' ? 'contain' : 'cover'
}
