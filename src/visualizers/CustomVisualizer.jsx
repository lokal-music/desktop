import React, { useEffect, useImperativeHandle, useMemo, useRef, useState } from 'react'
import { SkipForward } from 'lucide-react'
import CustomVideo from './CustomVideo'
import CustomShader from './CustomShader'
import { isPlayableCustomVisualizer } from './customVisualizers.mjs'
import { useTranslation } from '../i18n'

/**
 * Unified custom visualizer player that cycles across any combination of
 * user-supplied local video loops (.mp4, .mov, .webm...) and GLSL shaders.
 */
const CustomVisualizer = React.forwardRef(function CustomVisualizer({
  items = [],
  className = '',
  isPlaying = true,
  trackId = null,
  fit = 'cover',
  audioReactive = false,
  onPresetChange,
  showNextButton = false,
  rounded = false,
}, ref) {
  const { t } = useTranslation()
  const onPresetChangeRef = useRef(onPresetChange)
  onPresetChangeRef.current = onPresetChange

  const itemsKey = useMemo(
    () => items.map(item => `${item.id}:${item.kind || 'video'}:${item.fileUrl || ''}:${item.code ? item.code.length : 0}:${item.exists !== false ? 1 : 0}`).join('|'),
    [items],
  )
  const [failedIds, setFailedIds] = useState(() => new Set())
  const [activeId, setActiveId] = useState(null)

  useEffect(() => {
    setFailedIds(new Set())
  }, [itemsKey])

  const playable = useMemo(
    () => items.filter(item => isPlayableCustomVisualizer(item) && !failedIds.has(item.id)),
    [items, failedIds],
  )

  const currentIndex = useMemo(() => {
    if (!playable.length) return -1
    const found = playable.findIndex(item => item.id === activeId)
    return found >= 0 ? found : 0
  }, [playable, activeId])

  const currentItem = currentIndex >= 0 ? playable[currentIndex] : null

  useEffect(() => {
    if (!playable.length) {
      if (activeId !== null) setActiveId(null)
      onPresetChangeRef.current?.('')
      return
    }
    if (!currentItem || currentItem.id !== activeId) {
      setActiveId(playable[0].id)
    }
  }, [playable, currentItem, activeId])

  useEffect(() => {
    if (currentItem?.name) onPresetChangeRef.current?.(currentItem.name)
  }, [currentItem?.id, currentItem?.name])

  const stepRef = useRef(null)
  stepRef.current = (delta) => {
    if (playable.length < 2) return
    const nextIndex = ((currentIndex + delta) % playable.length + playable.length) % playable.length
    setActiveId(playable[nextIndex].id)
  }

  useImperativeHandle(ref, () => ({
    nextPreset: () => stepRef.current?.(1),
    previousPreset: () => stepRef.current?.(-1),
  }), [])

  const prevTrackRef = useRef(trackId)
  useEffect(() => {
    if (!trackId || trackId === prevTrackRef.current) return
    prevTrackRef.current = trackId
    if (playable.length < 2) return
    let nextIndex = currentIndex
    while (nextIndex === currentIndex) {
      nextIndex = Math.floor(Math.random() * playable.length)
    }
    setActiveId(playable[nextIndex].id)
  }, [trackId, playable, currentIndex])

  if (!currentItem) {
    return (
      <div className={`flex items-center justify-center bg-[#030305] px-6 text-center text-sm text-muted ${className}`}>
        <p>{t('No playable custom visualizers found. Check Settings > Visualizer.')}</p>
      </div>
    )
  }

  const roundedClass = rounded ? 'rounded-xl' : ''

  return (
    <div className={`group overflow-hidden bg-[#030305] ${roundedClass} ${className}`}>
      {currentItem.kind === 'shader' ? (
        <CustomShader
          key={currentItem.id}
          code={currentItem.code}
          name={currentItem.name}
          isPlaying={isPlaying}
          className="absolute inset-0 h-full w-full"
          rounded={rounded}
          onError={() => {
            if (playable.length > 1) {
              setFailedIds(prev => {
                const next = new Set(prev)
                next.add(currentItem.id)
                return next
              })
            }
          }}
        />
      ) : (
        <CustomVideo
          items={[currentItem]}
          className="absolute inset-0 h-full w-full"
          isPlaying={isPlaying}
          trackId={null}
          fit={fit}
          audioReactive={audioReactive}
          showNextButton={false}
          rounded={rounded}
        />
      )}
      {showNextButton && playable.length > 1 && (
        <button
          type="button"
          onClick={() => stepRef.current?.(1)}
          title={currentItem.name ? t('Next visualizer (now: {name})', { name: currentItem.name }) : t('Next visualizer')}
          aria-label={t('Next visualizer')}
          className="absolute bottom-2 right-2 z-10 rounded-full bg-black/40 p-1.5 text-white/80 opacity-0 transition-opacity hover:text-white group-hover:opacity-100 focus:opacity-100"
        >
          <SkipForward size={13} />
        </button>
      )}
    </div>
  )
})

export default CustomVisualizer
