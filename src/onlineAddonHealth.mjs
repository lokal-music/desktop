// Automatic Discovery can move past an unhealthy HTTP addon without changing
// the listener's saved provider priority or disabling explicitly chosen playback.
// Morneye packages can legitimately prepare a file and are not subject to this.
export const AUTOMATIC_HTTP_BUDGET_MS = 6000
export const AUTOMATIC_HTTP_PREPARE_BUDGET_MS = 6000
export const AUTOMATIC_HTTP_COOLDOWN_MS = 30000
export const AUTOMATIC_HTTP_FAILURE_THRESHOLD = 2

const transient = /(?:timed? ?out|timeout|too long to answer|network|could not (?:reach|connect)|limiting requests|rate[- ]?limit|\bHTTP (?:429|502|503|504)\b|\bE(?:CONNRESET|TIMEDOUT|CONNREFUSED)\b)/i

export function isHttpAddonSource(source) {
  return /^a-[0-9a-f]{10}$/.test(String(source?.id || '')) && source.package !== true
}

export function isTransientAddonFailure(error) {
  const message = typeof error === 'string' ? error : String(error?.message || error || '')
  return transient.test(message)
}

export function createHttpAddonHealth({
  cooldownMs = AUTOMATIC_HTTP_COOLDOWN_MS,
  failureThreshold = AUTOMATIC_HTTP_FAILURE_THRESHOLD,
  now = Date.now,
} = {}) {
  const blocked = new Map()
  const failures = new Map()
  const threshold = Math.max(1, Number(failureThreshold) || 1)
  return {
    // Only automatic routing can skip providers. Never skip all available
    // sources; always probe one if the entire configured set is cooling.
    shouldSkip(source, sources) {
      if (!isHttpAddonSource(source)) return false
      const until = blocked.get(source.id) || 0
      if (until <= now()) {
        if (until) {
          blocked.delete(source.id)
          failures.delete(source.id)
        }
        return false
      }
      const eligible = sources.filter(other =>
        !isHttpAddonSource(other) || (blocked.get(other.id) || 0) <= now())
      if (eligible.length) return true
      // If every source is cooling, retry only the highest-priority one.
      return sources.find(other => isHttpAddonSource(other))?.id !== source.id
    },
    failed(source, error) {
      if (!isHttpAddonSource(source)) return
      if (isTransientAddonFailure(error)) {
        const count = (failures.get(source.id) || 0) + 1
        failures.set(source.id, count)
        if (count >= threshold) blocked.set(source.id, now() + cooldownMs)
      } else {
        failures.delete(source.id)
        blocked.delete(source.id)
      }
    },
    succeeded(source) {
      if (isHttpAddonSource(source)) {
        failures.delete(source.id)
        blocked.delete(source.id)
      }
    },
    reset() {
      blocked.clear()
      failures.clear()
    },
  }
}

export const automaticHttpAddonHealth = createHttpAddonHealth()
