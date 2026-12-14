import React, { useEffect, useState } from 'react'
import { ExternalLink, KeyRound, CheckCircle2, Loader2, LogOut, RefreshCw } from 'lucide-react'
import { api } from '../api'
import { useTranslation } from '../i18n'

const notifySourcesChanged = () => window.dispatchEvent(new Event('lokal:addons-changed'))

export default function KouzuSettings({ settings, setSetting, reloadSettings }) {
  const { t } = useTranslation()
  const hasKey = !!String(settings?.kouzu_api_key || '').trim()
  const enabled = settings?.kouzu_enabled === '1' && hasKey
  const account = settings?.kouzu_account || ''

  const [keyInput, setKeyInput] = useState('')
  const [connecting, setConnecting] = useState(false)
  const [checking, setChecking] = useState(false)
  const [usage, setUsage] = useState(null)
  const [status, setStatus] = useState(null)

  useEffect(() => {
    if (!hasKey) {
      setUsage(null)
      return
    }
    let active = true
    api.kouzuCheckKey().then(res => {
      if (active && res?.ok) setUsage(res)
    }).catch(() => {})
    return () => { active = false }
  }, [hasKey])

  const handleToggle = async () => {
    if (!hasKey) return
    const next = enabled ? '0' : '1'
    await setSetting('kouzu_enabled', next)
    notifySourcesChanged()
  }

  const handleConnect = async () => {
    setConnecting(true)
    setStatus(null)
    try {
      const res = await api.kouzuConnect()
      if (res?.ok) {
        await reloadSettings?.()
        if (res.usage) setUsage(res.usage)
        setStatus({ ok: true, text: t('Connected to Kouzu. Lossless FLAC streaming is enabled.') })
        notifySourcesChanged()
      } else {
        setStatus({ ok: false, text: res?.error || t('Could not connect to Kouzu.') })
      }
    } catch (err) {
      setStatus({ ok: false, text: err?.message || t('Could not connect to Kouzu.') })
    } finally {
      setConnecting(false)
    }
  }

  const handleCancelConnect = async () => {
    await api.kouzuCancelConnect().catch(() => {})
    setConnecting(false)
  }

  const handleSaveManualKey = async (e) => {
    e?.preventDefault?.()
    const trimmed = keyInput.trim()
    if (!trimmed) return
    setChecking(true)
    setStatus(null)
    try {
      const res = await api.kouzuCheckKey(trimmed)
      if (res?.ok) {
        setKeyInput('')
        setUsage(res)
        await reloadSettings?.()
        setStatus({ ok: true, text: t('Kouzu API key verified and enabled.') })
        notifySourcesChanged()
      } else {
        setStatus({ ok: false, text: res?.error || t('Kouzu rejected that API key.') })
      }
    } catch (err) {
      setStatus({ ok: false, text: err?.message || t('Could not verify Kouzu API key.') })
    } finally {
      setChecking(false)
    }
  }

  const handleRefreshUsage = async () => {
    setChecking(true)
    setStatus(null)
    try {
      const res = await api.kouzuCheckKey()
      if (res?.ok) {
        setUsage(res)
      } else {
        setStatus({ ok: false, text: res?.error || t('Could not check Kouzu key.') })
      }
    } finally {
      setChecking(false)
    }
  }

  const handleDisconnect = async () => {
    setStatus(null)
    await api.kouzuDisconnect()
    setUsage(null)
    await reloadSettings?.()
    notifySourcesChanged()
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <span className="text-sm font-medium text-white">{t('Kouzu (Muzo Data)')}</span>
            {hasKey && (
              <span className="inline-flex items-center gap-1 rounded-full border border-emerald-400/30 bg-emerald-500/15 px-2 py-0.5 text-[10px] font-medium text-emerald-300">
                <CheckCircle2 size={11} />
                {account ? account : t('Connected')}
              </span>
            )}
          </div>
          <p className="mt-1 text-xs text-muted leading-relaxed">
            {t('Stream and download untouched lossless FLAC audio resolved via Kouzu (data.kouzu.in). Search uses zero Kouzu credits; free keys include daily lookups and unlimited FLAC streaming.')}
          </p>
          {usage && (
            <p className="mt-1.5 text-[11px] text-muted tabular-nums">
              {usage.remainingToday != null && usage.dailyLimit != null
                ? t('Daily credits remaining: {remaining} / {limit} · FLAC streaming: unlimited', { remaining: usage.remainingToday, limit: usage.dailyLimit })
                : t('API key active · FLAC streaming: unlimited')}
            </p>
          )}
        </div>
        <div className="flex items-center gap-2 shrink-0">
          {hasKey && (
            <button
              type="button"
              aria-pressed={enabled}
              onClick={handleToggle}
              className={`px-3.5 py-1.5 rounded-lg text-xs font-display uppercase tracking-wider border transition-colors ${enabled ? 'bg-accent/20 border-accent/50 text-accent' : 'border-border text-muted hover:text-white'}`}
            >
              {enabled ? t('On') : t('Off')}
            </button>
          )}
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        {!connecting ? (
          <button
            type="button"
            onClick={handleConnect}
            disabled={checking}
            className="inline-flex items-center gap-1.5 rounded-lg border border-accent/40 bg-accent/15 px-3 py-1.5 text-xs font-medium text-accent hover:bg-accent/25 transition-colors disabled:opacity-50"
          >
            <KeyRound size={13} />
            {hasKey ? t('Reconnect Kouzu') : t('Connect to Kouzu')}
          </button>
        ) : (
          <button
            type="button"
            onClick={handleCancelConnect}
            className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-card px-3 py-1.5 text-xs text-muted hover:text-white transition-colors"
          >
            <Loader2 size={13} className="animate-spin" />
            {t('Waiting for sign-in… (Cancel)')}
          </button>
        )}

        {hasKey && (
          <>
            <button
              type="button"
              onClick={handleRefreshUsage}
              disabled={checking}
              className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-card px-3 py-1.5 text-xs text-muted hover:text-white transition-colors disabled:opacity-50"
            >
              <RefreshCw size={12} className={checking ? 'animate-spin' : ''} />
              {t('Check quota')}
            </button>
            <button
              type="button"
              onClick={handleDisconnect}
              className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-card px-3 py-1.5 text-xs text-muted hover:text-red-300 hover:border-red-400/40 transition-colors"
            >
              <LogOut size={12} />
              {t('Disconnect')}
            </button>
          </>
        )}

        <a
          href="https://data.kouzu.in/"
          target="_blank"
          rel="noreferrer"
          className="inline-flex items-center gap-1 rounded-lg border border-border bg-card px-3 py-1.5 text-xs text-muted hover:text-white transition-colors"
        >
          <ExternalLink size={12} />
          data.kouzu.in
        </a>
      </div>

      <form onSubmit={handleSaveManualKey} className="flex flex-wrap items-center gap-2">
        <input
          type="password"
          value={keyInput}
          onChange={e => setKeyInput(e.target.value)}
          placeholder={hasKey ? t('Replace API key (muzo_live_…)') : t('Or paste your Kouzu API key (muzo_live_…)')}
          autoComplete="off"
          spellCheck={false}
          className="min-w-56 flex-1 rounded-lg border border-border bg-card px-3 py-1.5 text-xs text-white placeholder:text-muted/70 outline-none focus:border-accent/50"
        />
        <button
          type="submit"
          disabled={!keyInput.trim() || checking}
          className="rounded-lg border border-border bg-card px-3 py-1.5 text-xs text-white hover:border-accent/50 hover:text-accent transition-colors disabled:opacity-40"
        >
          {checking ? t('Verifying…') : t('Save key')}
        </button>
      </form>

      {status && (
        <p role="status" className={`text-xs ${status.ok ? 'text-emerald-300' : 'text-red-300'}`}>
          {status.text}
        </p>
      )}
    </div>
  )
}
