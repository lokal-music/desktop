// Sign-in popups for the scrobbling services, opened from Account Connections:
// numbered steps, nothing else.
//   Last.fm:     create an API account, key, secret, username, authorize.
//   ListenBrainz: get the user token, paste it, connect.

import { useTranslation } from '../i18n'
import React, { useEffect, useRef, useState } from 'react'
import { ExternalLink, Info, Loader2 } from 'lucide-react'
import Modal from './Modal'
import { api } from '../api'

const AUTH_TIMEOUT_MS = 120000
const input = 'w-full bg-card border border-border rounded-lg px-3 py-2 text-sm text-white outline-none placeholder:text-subtle focus:border-accent/50'

function Step({ n, children }) {
  const { t } = useTranslation()
  return (
    <div className="flex items-center gap-3">
      <span className="flex h-6 w-6 flex-shrink-0 items-center justify-center rounded-full border border-accent/40 bg-accent/10 text-[11px] font-display text-accent">{n}</span>
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  )
}

function LinkButton({ href, children }) {
  const { t } = useTranslation()
  return (
    <button type="button" onClick={() => api.openExternal(href)}
      className="inline-flex items-center gap-2 rounded-lg border border-border bg-card px-3 py-2 text-sm text-white/85 hover:border-accent/30 hover:text-white">
      {children} <ExternalLink size={13} className="text-muted" />
    </button>
  )
}

function PrimaryButton({ onClick, disabled, busy, children }) {
  const { t } = useTranslation()
  return (
    <button type="button" onClick={onClick} disabled={disabled}
      className="inline-flex w-full items-center justify-center gap-2 rounded-xl bg-accent px-4 py-2.5 text-sm font-medium text-base hover:bg-accent-dim disabled:opacity-40">
      {busy && <Loader2 size={14} className="animate-spin" />}{children}
    </button>
  )
}

function Status({ status }) {
  const { t } = useTranslation()
  return status?.message ? <p role="status" className={`text-xs ${status.error ? 'text-red-400' : 'text-muted'}`}>{t(status.message)}</p> : null
}

/**
 * Last.fm: the API account's key and secret, the username, then authorization
 * in the browser. Calls onConnected(settings patch) once the session is saved.
 */
export function LastfmSignInModal({ open, onClose, settings = {}, onConnected }) {
  const { t } = useTranslation()
  const [form, setForm] = useState({ key: '', secret: '', username: '' })
  const [status, setStatus] = useState(null) // { message, error?, busy? }
  const cleanupRef = useRef(null)

  const stop = () => { cleanupRef.current?.(); cleanupRef.current = null }
  useEffect(() => {
    if (!open) return undefined
    setForm({ key: settings.lastfm_api_key || '', secret: settings.lastfm_api_secret || '', username: settings.lastfm_username || '' })
    setStatus(null)
    return stop
  }, [open]) // eslint-disable-line react-hooks/exhaustive-deps

  const close = () => { stop(); onClose?.() }
  const field = name => event => setForm(f => ({ ...f, [name]: event.target.value }))
  const ready = form.key.trim() && form.secret.trim() && form.username.trim()

  const authorize = async () => {
    if (!ready || status?.busy) return
    stop()
    const key = form.key.trim()
    const secret = form.secret.trim()
    const username = form.username.trim()
    const saved = await Promise.resolve(api.saveSettings({ lastfm_api_key: key, lastfm_api_secret: secret, lastfm_username: username, lastfm_enabled: '1' })).catch(e => ({ error: e.message }))
    if (saved?.error) { setStatus({ message: saved.error, error: true }); return }
    onConnected?.({ lastfm_api_key: key, lastfm_api_secret: secret, lastfm_username: username, lastfm_enabled: '1' })
    setStatus({ message: t('Waiting for Last.fm…'), busy: true })

    let done = false
    const timer = setTimeout(() => { if (!done) { stop(); setStatus({ message: t('Authorization timed out. Try again.'), error: true }) } }, AUTH_TIMEOUT_MS)
    const off = api.onLastfmAuthToken?.(async token => {
      if (!token || done) return
      done = true
      stop()
      setStatus({ message: t('Connecting…'), busy: true })
      const result = await Promise.resolve(api.lastfmConnect(key, secret, token)).catch(e => ({ error: e.message }))
      if (!result?.sessionKey) { setStatus({ message: t(result?.error || 'Last.fm refused the authorization.'), error: true }); return }
      const patch = { lastfm_auth_token: token, lastfm_session_key: result.sessionKey, lastfm_username: result.username || username }
      const stored = await Promise.resolve(api.saveSettings(patch)).catch(e => ({ error: e.message }))
      if (stored?.error) { setStatus({ message: stored.error, error: true }); return }
      onConnected?.(patch)
      setStatus(null)
      onClose?.()
    })
    cleanupRef.current = () => { done = true; clearTimeout(timer); off?.() }
    try {
      await api.lastfmAuthorize(key)
    } catch (e) {
      stop()
      setStatus({ message: t(e?.message || 'Could not open Last.fm.'), error: true })
    }
  }

  return (
    <Modal open={open} onClose={close} title={t("Sign in to Last.fm")} width="max-w-sm">
      <div className="space-y-4">
        <Step n={1}>
          <div className="flex items-center gap-2">
            <LinkButton href="https://www.last.fm/api/account/create">{t('Create an API account')}</LinkButton>
            <span className="group/info relative inline-flex items-center">
              <button
                type="button"
                tabIndex={0}
                aria-label={t('Existing Last.fm API keys continue scrobbling for free. As of Dec 2026, creating new API keys and using Last.fm Discovery or Loved Tracks require Last.fm Pro. For free, keyless scrobbling, Discovery, and Daily/Weekly playlists, use ListenBrainz.')}
                title={t('Existing Last.fm API keys continue scrobbling for free. As of Dec 2026, creating new API keys and using Last.fm Discovery or Loved Tracks require Last.fm Pro. For free, keyless scrobbling, Discovery, and Daily/Weekly playlists, use ListenBrainz.')}
                className="inline-flex h-6 w-6 items-center justify-center rounded-full text-muted/75 transition-colors hover:text-white focus:outline-none focus-visible:text-white"
              >
                <Info size={14} />
              </button>
              <span
                role="tooltip"
                className="pointer-events-none invisible absolute top-full right-0 z-30 mt-2 w-64 rounded-lg border border-border bg-elevated px-3 py-2 text-[11px] font-normal leading-relaxed text-white/90 opacity-0 shadow-xl transition-opacity duration-150 group-hover/info:visible group-hover/info:opacity-100 group-focus-within/info:visible group-focus-within/info:opacity-100"
              >
                {t('Existing Last.fm API keys continue scrobbling for free. As of Dec 2026, creating new API keys and using Last.fm Discovery or Loved Tracks require Last.fm Pro. For free, keyless scrobbling, Discovery, and Daily/Weekly playlists, use ListenBrainz.')}
              </span>
            </span>
          </div>
        </Step>
        <Step n={2}><input aria-label={t("API key")} value={form.key} onChange={field('key')} placeholder={t("API key")} spellCheck={false} autoComplete="off" className={input} /></Step>
        <Step n={3}><input aria-label={t("Shared secret")} type="password" value={form.secret} onChange={field('secret')} placeholder={t("Shared secret")} spellCheck={false} autoComplete="off" className={input} /></Step>
        <Step n={4}><input aria-label={t("Username")} value={form.username} onChange={field('username')} placeholder={t("Username")} spellCheck={false} autoComplete="off" className={input} /></Step>
        <Step n={5}><PrimaryButton onClick={authorize} disabled={!ready || status?.busy} busy={status?.busy}>{t('Authorize')}</PrimaryButton></Step>
        <Status status={status} />
      </div>
    </Modal>
  )
}

/** ListenBrainz: the user token from listenbrainz.org/settings. Calls onConnected() once it's accepted. */
export function ListenBrainzSignInModal({ open, onClose, onConnected }) {
  const { t } = useTranslation()
  const [token, setToken] = useState('')
  const [status, setStatus] = useState(null)
  useEffect(() => { if (open) { setToken(''); setStatus(null) } }, [open])

  const connect = async () => {
    if (!token.trim() || status?.busy) return
    setStatus({ message: t('Connecting…'), busy: true })
    const result = await Promise.resolve(api.listenbrainzConnect(token.trim())).catch(e => ({ error: e.message }))
    if (!result?.ok) { setStatus({ message: t(result?.error || 'ListenBrainz refused the token.'), error: true }); return }
    setStatus(null)
    onConnected?.()
    onClose?.()
  }

  return (
    <Modal open={open} onClose={onClose} title={t("Sign in to ListenBrainz")} width="max-w-sm">
      <div className="space-y-4">
        <p className="text-xs leading-relaxed text-muted">
          {t('Free, open, and no API key required — includes scrobbling, Discovery, recommendations, and Daily/Weekly playlists.')}
        </p>
        <Step n={1}><LinkButton href="https://listenbrainz.org/settings/">{t('Get your user token')}</LinkButton></Step>
        <Step n={2}>
          <input aria-label={t("User token")} type="password" value={token} onChange={e => { setToken(e.target.value); setStatus(null) }}
            onKeyDown={e => { if (e.key === 'Enter') connect() }} placeholder={t("User token")} spellCheck={false} autoComplete="off" className={input} />
        </Step>
        <Step n={3}><PrimaryButton onClick={connect} disabled={!token.trim() || status?.busy} busy={status?.busy}>{t('Connect')}</PrimaryButton></Step>
        <Status status={status} />
      </div>
    </Modal>
  )
}
