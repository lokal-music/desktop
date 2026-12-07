import React, { useEffect, useImperativeHandle, useMemo, useRef, useState } from 'react'
import { SkipForward } from 'lucide-react'
import { animateWhileVisible, isWindowHidden, onWindowVisibility } from '../windowVisibility'
import { getAnalyser, useAnalyserVersion } from './audio'
import { useTranslation } from '../i18n'

const FRAME_MS = 1000 / 30

const CustomVideo = React.forwardRef(function CustomVideo({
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
  const videoRef = useRef(null)
  const playingRef = useRef(isPlaying)
  playingRef.current = isPlaying
  const onPresetChangeRef = useRef(onPresetChange)
  onPresetChangeRef.current = onPresetChange

  const itemsKey = useMemo(
    () => items.map(item => `${item.id}:${item.fileUrl || ''}:${item.exists !== false ? 1 : 0}`).join('|'),
    [items],
  )
  const [failedIds, setFailedIds] = useState(() => new Set())
  const [activeId, setActiveId] = useState(null)
  const [ready, setReady] = useState(false)
  const analyserVersion = useAnalyserVersion()

  useEffect(() => {
    setFailedIds(new Set())
  }, [itemsKey])

  const playable = useMemo(
    () => items.filter(item => item?.fileUrl && item.exists !== false && !failedIds.has(item.id)),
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
    setReady(false)
    setActiveId(playable[nextIndex].id)
  }

  useImperativeHandle(ref, () => ({
    nextPreset: () => stepRef.current?.(1),
    previousPreset: () => stepRef.current?.(-1),
  }), [])

  // Rotate to another custom visualizer when a new track starts, matching MilkDrop.
  const prevTrackRef = useRef(trackId)
  useEffect(() => {
    if (!trackId || trackId === prevTrackRef.current) return
    prevTrackRef.current = trackId
    if (playable.length < 2) return
    let nextIndex = currentIndex
    while (nextIndex === currentIndex) {
      nextIndex = Math.floor(Math.random() * playable.length)
    }
    setReady(false)
    setActiveId(playable[nextIndex].id)
  }, [trackId, playable, currentIndex])

  // Sync video playback with player play/pause and window visibility.
  useEffect(() => {
    const video = videoRef.current
    if (!video || !currentItem?.fileUrl) return
    if (isPlaying && !isWindowHidden()) video.play().catch(() => {})
    else video.pause()
  }, [currentItem?.fileUrl, isPlaying])

  useEffect(() => onWindowVisibility((hidden) => {
    const video = videoRef.current
    if (!video) return
    if (hidden || !playingRef.current) video.pause()
    else video.play().catch(() => {})
  }), [])

  // Optional subtle audio-reactive bass pulse directly on the video element.
  useEffect(() => {
    const video = videoRef.current
    if (!video) return undefined
    if (!audioReactive) {
      video.style.transform = ''
      video.style.filter = ''
      return undefined
    }
    const analyser = getAnalyser()
    if (!analyser) return undefined
    const bins = new Uint8Array(analyser.frequencyBinCount)
    let smooth = 0
    let lastDraw = 0
    const stop = animateWhileVisible(now => {
      if (now - lastDraw < FRAME_MS) return
      lastDraw = now
      const el = videoRef.current
      if (!el) return
      if (!playingRef.current) {
        if (smooth > 0.001) {
          smooth *= 0.82
          el.style.transform = `scale(${(1 + smooth * 0.055).toFixed(4)})`
          el.style.filter = `brightness(${(1 + smooth * 0.16).toFixed(4)})`
        } else {
          el.style.transform = ''
          el.style.filter = ''
        }
        return
      }
      analyser.getByteFrequencyData(bins)
      const bassCount = Math.max(4, Math.min(12, bins.length))
      let sum = 0
      for (let i = 0; i < bassCount; i++) sum += bins[i]
      const level = sum / (bassCount * 255)
      smooth += (level - smooth) * 0.25
      const scale = 1 + smooth * 0.055
      const brightness = 1 + smooth * 0.16
      el.style.transform = `scale(${scale.toFixed(4)})`
      el.style.filter = `brightness(${brightness.toFixed(4)})`
    })
    return () => {
      stop?.()
      if (videoRef.current) {
        videoRef.current.style.transform = ''
        videoRef.current.style.filter = ''
      }
    }
  }, [audioReactive, analyserVersion, currentItem?.id])

  const handleError = () => {
    if (!currentItem) return
    console.warn(`[visualizer] Custom video could not play: ${currentItem.path}`)
    setReady(false)
    setFailedIds(prev => {
      const next = new Set(prev)
      next.add(currentItem.id)
      return next
    })
  }

  if (!currentItem) {
    return (
      <div className={`flex items-center justify-center bg-[#030305] px-6 text-center text-sm text-muted ${className}`}>
        <p>{t('No playable custom video visualizers found. Check Settings > Visualizer or try H.264 MP4/WebM files.')}</p>
      </div>
    )
  }

  const objectFitClass = fit === 'contain' ? 'object-contain' : 'object-cover'
  const roundedClass = rounded ? 'rounded-xl' : ''

  return (
    <div className={`group overflow-hidden bg-[#030305] ${roundedClass} ${className}`}>
      <video
        ref={videoRef}
        key={currentItem.fileUrl}
        src={currentItem.fileUrl}
        muted
        loop
        playsInline
        autoPlay={isPlaying}
        preload="auto"
        disablePictureInPicture
        disableRemotePlayback
        controls={false}
        tabIndex={-1}
        aria-hidden="true"
        onLoadedData={() => setReady(true)}
        onPlaying={() => setReady(true)}
        onError={handleError}
        onContextMenu={event => event.preventDefault()}
        className={`pointer-events-none absolute inset-0 h-full w-full select-none ${objectFitClass} ${roundedClass}`}
        style={{ opacity: ready ? 1 : 0, transition: 'opacity 280ms ease' }}
      />
      {showNextButton && playable.length > 1 && (
        <button
          type="button"
          onClick={() => stepRef.current?.(1)}
          title={currentItem.name ? t('Next visualizer (now: {name})', { name: currentItem.name }) : t('Next visualizer')}
          aria-label={t('Next visualizer')}
          className="absolute bottom-2 right-2 rounded-full bg-black/40 p-1.5 text-white/80 opacity-0 transition-opacity hover:text-white group-hover:opacity-100 focus:opacity-100"
        >
          <SkipForward size={13} />
        </button>
      )}
    </div>
  )
})

export default CustomVideo
