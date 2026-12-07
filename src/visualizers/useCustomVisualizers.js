import { useEffect, useMemo, useState } from 'react'
import { api } from '../api'
import { normalizeCustomVisualizers } from './customVisualizers.mjs'

/**
 * Resolve saved custom visualizers (videos & GLSL shaders) through Electron
 * so file-backed entries get a valid file:// URL or UTF-8 shader source and an
 * up-to-date `exists` flag. Inline GLSL shaders also work without Electron.
 */
export function useResolvedCustomVisualizers(rawValue, { active = true, onlyEnabled = false } = {}) {
  const normalized = useMemo(() => {
    const list = normalizeCustomVisualizers(rawValue)
    return onlyEnabled ? list.filter(item => item.enabled) : list
  }, [rawValue, onlyEnabled])
  const listKey = useMemo(
    () => normalized
      .map(item => `${item.id}:${item.kind || 'video'}:${item.path}:${item.name}:${item.enabled ? 1 : 0}:${item.code || ''}`)
      .join('|'),
    [normalized],
  )
  const [resolved, setResolved] = useState(normalized)

  useEffect(() => {
    if (!active) return undefined
    if (!normalized.length) {
      setResolved([])
      return undefined
    }
    let live = true
    api.resolveCustomVisualizers(normalized)
      .then(items => {
        if (!live) return
        if (Array.isArray(items) && items.length) {
          setResolved(items)
        } else {
          setResolved(normalized)
        }
      })
      .catch(() => {
        if (live) setResolved(normalized)
      })
    return () => { live = false }
  }, [active, listKey]) // eslint-disable-line react-hooks/exhaustive-deps

  return resolved
}
