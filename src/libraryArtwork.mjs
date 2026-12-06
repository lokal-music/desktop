/**
 * Resolve thumbnail and full-resolution artwork URLs for a Library track.
 *
 * Local cached covers are 150x150 WebP thumbnails; cover/grid views layer the
 * original embedded or folder image on top via api.fullArtworkURL(track.id),
 * while remote artwork_url entries are upgraded by QualityImage.
 */
export function libraryTrackArtworkSources(track, api) {
  if (!track) return { thumbnail: null, full: null }
  if (track.artwork_path) {
    const thumbnail = api.isElectron
      ? api.fileURL(track.artwork_path)
      : (track.id ? api.artworkURL(track.id) : null)
    const isGeneratedThumb = /\.webp$/i.test(String(track.artwork_path))
    const full = isGeneratedThumb && track.id
      ? api.fullArtworkURL(track.id)
      : (api.isElectron
          ? api.fileURL(track.artwork_path)
          : (track.id ? api.fullArtworkURL(track.id) : null))
    return { thumbnail, full: full || thumbnail }
  }
  if (track.artwork_url) {
    return { thumbnail: track.artwork_url, full: track.artwork_url }
  }
  return { thumbnail: null, full: null }
}
