import React, { useEffect, useState } from 'react'
import FadeImg from './FadeImg'
import QualityImage from './QualityImage'
import { api } from '../api'
import { libraryTrackArtworkSources } from '../libraryArtwork.mjs'

/**
 * Renders a track cover for Library views. In cover/grid view (`highQuality`),
 * shows the fast cached thumbnail underneath and lazily layers the original
 * full-resolution cover on top, falling back to the thumbnail on error.
 * Remote artwork URLs are upgraded to high-resolution CDN variants via QualityImage.
 */
export default function LibraryCoverArt({
  track,
  alt = '',
  className = 'w-full h-full object-cover',
  highQuality = true,
}) {
  const { thumbnail, full } = libraryTrackArtworkSources(track, api)
  const [fullFailed, setFullFailed] = useState(false)

  useEffect(() => {
    setFullFailed(false)
  }, [full, thumbnail])

  if (!thumbnail && !full) return null

  if (!highQuality) {
    return <FadeImg src={thumbnail || full} alt={alt} className={className} />
  }

  if (!full || full === thumbnail) {
    return <QualityImage src={full || thumbnail} alt={alt} className={className} />
  }

  return (
    <>
      {thumbnail && <FadeImg src={thumbnail} alt={alt} className={`relative ${className}`} />}
      {!fullFailed && (
        <QualityImage
          src={full}
          alt=""
          className={`absolute inset-0 ${className}`}
          onError={() => setFullFailed(true)}
        />
      )}
    </>
  )
}
