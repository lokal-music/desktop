import React, { useMemo, useState } from 'react'
import { AlertTriangle, Code2, Film, FolderOpen, Pencil, Plus, Trash2, X } from 'lucide-react'
import { api } from '../api'
import { useTranslation } from '../i18n'
import {
  createInlineShaderVisualizer,
  isPlayableCustomVisualizer,
  mergeCustomVisualizers,
  normalizeCustomVisualizerFit,
  normalizeCustomVisualizers,
  normalizeVisualizerSource,
} from '../visualizers/customVisualizers.mjs'
import { DEFAULT_GLSL_TEMPLATE } from '../visualizers/glslShader.mjs'
import { useResolvedCustomVisualizers } from '../visualizers/useCustomVisualizers'

const SOURCE_OPTIONS = [
  { id: 'milkdrop', label: 'MilkDrop' },
  { id: 'custom', label: 'Custom' },
  { id: 'mixed', label: 'MilkDrop + Custom' },
]

const FIT_OPTIONS = [
  { id: 'cover', label: 'Fill (Cover)' },
  { id: 'contain', label: 'Fit (Contain)' },
]

function serializeCustomVisualizers(items) {
  return JSON.stringify(items.map(item => {
    if (item.kind === 'shader' && !item.path && item.code) {
      return {
        id: item.id,
        kind: 'shader',
        name: item.name,
        code: item.code,
        enabled: item.enabled !== false,
      }
    }
    return {
      id: item.id,
      kind: item.kind || 'video',
      name: item.name,
      path: item.path,
      enabled: item.enabled !== false,
    }
  }))
}

export default function CustomVisualizerSettings({ settings, set, Row }) {
  const { t } = useTranslation()
  const [busy, setBusy] = useState(false)
  const [statusMessage, setStatusMessage] = useState('')
  const [shaderEditor, setShaderEditor] = useState(null) // { id: string | null, name: string, code: string }

  const savedItems = useMemo(
    () => normalizeCustomVisualizers(settings.custom_visualizers),
    [settings.custom_visualizers],
  )
  const resolvedItems = useResolvedCustomVisualizers(settings.custom_visualizers, {
    active: savedItems.length > 0,
    onlyEnabled: false,
  })
  const displayItems = resolvedItems.length === savedItems.length ? resolvedItems : savedItems
  const enabledCount = displayItems.filter(isPlayableCustomVisualizer).length
  const hasCustom = displayItems.length > 0
  const hasVideo = displayItems.some(item => item.kind !== 'shader')
  const hasEnabledCustom = enabledCount > 0
  const effectiveSource = normalizeVisualizerSource(settings.visualizer_source, hasEnabledCustom)
  const selectedSource = settings.visualizer_source || effectiveSource
  const fit = normalizeCustomVisualizerFit(settings.custom_visualizer_fit)
  const audioReactive = settings.custom_visualizer_audio_reactive === '1'

  const saveItems = (nextItems, { autoActivate = false } = {}) => {
    set('custom_visualizers', serializeCustomVisualizers(nextItems))
    if (autoActivate && savedItems.length === 0 && nextItems.length > 0 && (!settings.visualizer_source || settings.visualizer_source === 'milkdrop')) {
      set('visualizer_source', 'custom')
    }
    if (nextItems.length === 0 && settings.visualizer_source === 'custom') {
      set('visualizer_source', 'milkdrop')
    }
  }

  const handleAddFiles = async () => {
    setBusy(true)
    setStatusMessage('')
    try {
      const result = await api.pickCustomVisualizerFiles()
      if (result?.error) {
        setStatusMessage(result.error)
        return
      }
      if (result?.canceled || !result?.items?.length) return
      const merged = mergeCustomVisualizers(savedItems, result.items)
      const added = merged.length - savedItems.length
      saveItems(merged, { autoActivate: true })
      setStatusMessage(
        added > 0
          ? t('Added {count} custom visualizer(s).', { count: added })
          : t('Those files are already in your custom visualizers.'),
      )
    } finally {
      setBusy(false)
    }
  }

  const handleAddFolder = async () => {
    setBusy(true)
    setStatusMessage('')
    try {
      const result = await api.pickCustomVisualizerFolder()
      if (result?.error) {
        setStatusMessage(result.error)
        return
      }
      if (result?.canceled) return
      if (!result?.items?.length) {
        setStatusMessage(t('No supported video or GLSL shader files were found in that folder.'))
        return
      }
      const merged = mergeCustomVisualizers(savedItems, result.items)
      const added = merged.length - savedItems.length
      saveItems(merged, { autoActivate: true })
      setStatusMessage(
        added > 0
          ? t('Imported {count} custom visualizer(s) from folder.', { count: added })
          : t('All supported visualizers in that folder are already added.'),
      )
    } finally {
      setBusy(false)
    }
  }

  const openNewShaderEditor = () => {
    setStatusMessage('')
    setShaderEditor({
      id: null,
      name: t('Audio Ring GLSL'),
      code: DEFAULT_GLSL_TEMPLATE,
    })
  }

  const openEditShaderEditor = (item) => {
    setStatusMessage('')
    setShaderEditor({
      id: item.id,
      name: item.name,
      code: item.code || DEFAULT_GLSL_TEMPLATE,
    })
  }

  const saveShaderEditor = () => {
    if (!shaderEditor) return
    const trimmedCode = shaderEditor.code.trim()
    if (!trimmedCode) {
      setStatusMessage(t('Paste or enter GLSL shader code before saving.'))
      return
    }
    const cleanName = shaderEditor.name.trim() || t('Custom GLSL Shader')
    if (shaderEditor.id) {
      const next = savedItems.map(item => (
        item.id === shaderEditor.id
          ? { ...item, name: cleanName, code: trimmedCode }
          : item
      ))
      saveItems(next)
      setStatusMessage(t('Updated GLSL shader "{name}".', { name: cleanName }))
    } else {
      const created = createInlineShaderVisualizer({ name: cleanName, code: trimmedCode })
      saveItems([...savedItems, created], { autoActivate: true })
      setStatusMessage(t('Added GLSL shader "{name}".', { name: cleanName }))
    }
    setShaderEditor(null)
  }

  const toggleItem = (id) => {
    const next = savedItems.map(item => (item.id === id ? { ...item, enabled: !item.enabled } : item))
    saveItems(next)
  }

  const removeItem = (id) => {
    const next = savedItems.filter(item => item.id !== id)
    saveItems(next)
    if (shaderEditor?.id === id) setShaderEditor(null)
  }

  const clearAll = () => {
    saveItems([])
    setShaderEditor(null)
    setStatusMessage('')
  }

  return (
    <>
      <Row
        label={t('Visualizer source')}
        desc={t('Choose whether full-screen, mini, and side-panel visualizers use built-in MilkDrop presets, your custom videos and GLSL shaders, or both.')}
      >
        <div className="flex flex-wrap gap-1.5" role="group" aria-label={t('Visualizer source')}>
          {SOURCE_OPTIONS.map(({ id, label }) => {
            const active = selectedSource === id
            const disabled = id !== 'milkdrop' && !hasEnabledCustom
            return (
              <button
                key={id}
                type="button"
                aria-pressed={active}
                disabled={disabled}
                onClick={() => set('visualizer_source', id)}
                className={`rounded-lg border px-3 py-1.5 text-xs font-display uppercase tracking-wider transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${active ? 'border-accent/50 bg-accent/20 text-accent' : 'border-border text-muted hover:text-white'}`}
              >
                {t(label)}
              </button>
            )
          })}
        </div>
      </Row>

      <Row
        stacked
        label={t('Custom visualizers')}
        desc={t('Add video loops (.mp4, .mov, .webm, .m4v, .mkv, .ogv) or GLSL/HLSL shaders (.glsl, .frag, .fs, .fsh, .shader, .hlsl, .fx, or pasted Shadertoy/GLSL/HLSL code).')}
      >
        <div className="space-y-3">
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={busy || !api.isElectron}
              onClick={handleAddFiles}
              className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-card px-3 py-2 text-xs font-medium text-white transition hover:border-accent/50 hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-50"
            >
              <Plus size={14} />
              <span>{t('Add videos / shaders')}</span>
            </button>
            <button
              type="button"
              disabled={busy || !api.isElectron}
              onClick={handleAddFolder}
              className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-card px-3 py-2 text-xs font-medium text-white transition hover:border-accent/50 hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-50"
            >
              <FolderOpen size={14} />
              <span>{t('Add folder')}</span>
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={openNewShaderEditor}
              className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-card px-3 py-2 text-xs font-medium text-white transition hover:border-accent/50 hover:bg-elevated disabled:cursor-not-allowed disabled:opacity-50"
            >
              <Code2 size={14} />
              <span>{t('New GLSL shader')}</span>
            </button>
            {hasCustom && (
              <button
                type="button"
                disabled={busy}
                onClick={clearAll}
                className="inline-flex items-center gap-1.5 rounded-lg border border-border/70 px-3 py-2 text-xs text-muted transition hover:border-red-500/40 hover:text-red-300"
              >
                <Trash2 size={13} />
                <span>{t('Clear all')}</span>
              </button>
            )}
            {hasCustom && (
              <span className="ml-auto text-[11px] text-muted">
                {t('{enabled}/{total} enabled', { enabled: enabledCount, total: displayItems.length })}
              </span>
            )}
          </div>

          {!api.isElectron && (
            <p className="text-xs text-muted">{t('Local video and shader files require the desktop app; inline GLSL shaders work anywhere.')}</p>
          )}

          {statusMessage && (
            <p className="text-xs text-accent">{statusMessage}</p>
          )}

          {shaderEditor && (
            <div className="space-y-2.5 rounded-xl border border-accent/30 bg-card/80 p-3.5">
              <div className="flex items-center justify-between gap-2">
                <span className="text-xs font-medium text-white">
                  {shaderEditor.id ? t('Edit GLSL shader') : t('New GLSL shader')}
                </span>
                <button
                  type="button"
                  onClick={() => setShaderEditor(null)}
                  aria-label={t('Close shader editor')}
                  className="rounded-md p-1 text-muted hover:bg-white/10 hover:text-white"
                >
                  <X size={14} />
                </button>
              </div>
              <input
                type="text"
                value={shaderEditor.name}
                onChange={event => setShaderEditor(prev => ({ ...prev, name: event.target.value }))}
                placeholder={t('Shader name')}
                aria-label={t('Shader name')}
                className="w-full rounded-lg border border-border bg-elevated px-3 py-2 text-xs text-white outline-none placeholder:text-muted focus:border-accent/60"
              />
              <textarea
                value={shaderEditor.code}
                onChange={event => setShaderEditor(prev => ({ ...prev, code: event.target.value }))}
                rows={10}
                spellCheck={false}
                placeholder="void mainImage(out vec4 fragColor, in vec2 fragCoord) { ... }"
                aria-label={t('GLSL shader code')}
                className="w-full resize-y rounded-lg border border-border bg-black/50 p-3 font-mono text-[11px] leading-relaxed text-white/90 outline-none placeholder:text-muted focus:border-accent/60"
              />
              <p className="text-[11px] leading-relaxed text-muted">
                {t('Supports Shadertoy (mainImage) and standard GLSL (void main). Uniforms: iResolution, iTime, iChannel0 (FFT + waveform), iBass, iMid, iTreble, iAudioLevel, beat, energy.')}
              </p>
              <div className="flex items-center justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setShaderEditor(null)}
                  className="rounded-lg border border-border px-3 py-1.5 text-xs text-muted transition hover:text-white"
                >
                  {t('Cancel')}
                </button>
                <button
                  type="button"
                  onClick={saveShaderEditor}
                  className="rounded-lg bg-accent px-3.5 py-1.5 text-xs font-medium text-white transition hover:brightness-110"
                >
                  {t('Save shader')}
                </button>
              </div>
            </div>
          )}

          {hasCustom && (
            <div className="max-h-56 divide-y divide-border/50 overflow-y-auto rounded-xl border border-border bg-card/60">
              {displayItems.map(item => {
                const isShader = item.kind === 'shader'
                const missing = item.exists === false
                return (
                  <div key={item.id} className="flex items-center gap-3 px-3 py-2.5 text-xs">
                    <input
                      type="checkbox"
                      checked={item.enabled}
                      onChange={() => toggleItem(item.id)}
                      aria-label={t('Enable {name}', { name: item.name })}
                      className="h-3.5 w-3.5 shrink-0 accent-accent"
                    />
                    {isShader
                      ? <Code2 size={14} className="shrink-0 text-accent/80" />
                      : <Film size={14} className="shrink-0 text-muted" />}
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <span className={`truncate font-medium ${item.enabled && !missing ? 'text-white' : 'text-muted'}`}>
                          {item.name}
                        </span>
                        {item.ext && (
                          <span className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] uppercase tracking-wider ${isShader ? 'bg-accent/15 text-accent' : 'bg-white/10 text-white/70'}`}>
                            {item.ext}
                          </span>
                        )}
                        {missing && (
                          <span className="inline-flex shrink-0 items-center gap-1 rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-300">
                            <AlertTriangle size={10} />
                            {t('File missing')}
                          </span>
                        )}
                      </div>
                      <p className="truncate text-[11px] text-muted/80" title={item.path || t('Inline GLSL shader')}>
                        {item.path || t('Inline GLSL shader')}
                      </p>
                    </div>
                    {isShader && item.inline && (
                      <button
                        type="button"
                        onClick={() => openEditShaderEditor(item)}
                        title={t('Edit shader')}
                        aria-label={t('Edit {name}', { name: item.name })}
                        className="shrink-0 rounded-md p-1 text-muted transition hover:bg-white/10 hover:text-white"
                      >
                        <Pencil size={13} />
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => removeItem(item.id)}
                      title={t('Remove visualizer')}
                      aria-label={t('Remove {name}', { name: item.name })}
                      className="shrink-0 rounded-md p-1 text-muted transition hover:bg-white/10 hover:text-white"
                    >
                      <X size={14} />
                    </button>
                  </div>
                )
              })}
            </div>
          )}
        </div>
      </Row>

      {hasVideo && (
        <>
          <Row
            label={t('Custom video scaling')}
            desc={t('Fill crops to cover the entire screen; Fit shows the whole video frame without cropping.')}
          >
            <div className="flex flex-wrap gap-1.5" role="group" aria-label={t('Custom video scaling')}>
              {FIT_OPTIONS.map(({ id, label }) => (
                <button
                  key={id}
                  type="button"
                  aria-pressed={fit === id}
                  onClick={() => set('custom_visualizer_fit', id)}
                  className={`rounded-lg border px-3 py-1.5 text-xs font-display uppercase tracking-wider transition-colors ${fit === id ? 'border-accent/50 bg-accent/20 text-accent' : 'border-border text-muted hover:text-white'}`}
                >
                  {t(label)}
                </button>
              ))}
            </div>
          </Row>

          <Row
            label={t('Audio-reactive pulse')}
            desc={t('Subtly pulse custom video zoom and brightness with the bass of the playing track.')}
          >
            <button
              type="button"
              role="switch"
              aria-checked={audioReactive}
              onClick={() => set('custom_visualizer_audio_reactive', audioReactive ? '0' : '1')}
              className={`rounded-lg border px-4 py-1.5 text-xs font-display uppercase tracking-wider transition-colors ${audioReactive ? 'border-accent/50 bg-accent/20 text-accent' : 'border-border text-muted hover:text-white'}`}
            >
              {audioReactive ? t('On') : t('Off')}
            </button>
          </Row>
        </>
      )}
    </>
  )
}
