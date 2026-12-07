import React, { useEffect, useRef, useState } from 'react'
import { animateWhileVisible } from '../windowVisibility'
import { getAnalyser, useAnalyserVersion } from './audio'
import { prepareFragmentShaderSource } from './glslShader.mjs'
import { useTranslation } from '../i18n'

const AUDIO_TEX_WIDTH = 256
const MAX_DPR = 1.5

function compileShader(gl, type, source) {
  const shader = gl.createShader(type)
  if (!shader) return { error: 'Could not allocate WebGL shader.' }
  gl.shaderSource(shader, source)
  gl.compileShader(shader)
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(shader) || 'Shader compilation failed.'
    gl.deleteShader(shader)
    return { error: log.trim() }
  }
  return { shader }
}

export default function CustomShader({
  code = '',
  name = '',
  isPlaying = true,
  className = '',
  rounded = false,
  onError,
}) {
  const { t } = useTranslation()
  const canvasRef = useRef(null)
  const playingRef = useRef(isPlaying)
  playingRef.current = isPlaying
  const onErrorRef = useRef(onError)
  onErrorRef.current = onError
  const mouseRef = useRef([0, 0, 0, 0])
  const [compileError, setCompileError] = useState('')
  const analyserVersion = useAnalyserVersion()

  useEffect(() => {
    const canvas = canvasRef.current
    if (!canvas) return undefined

    setCompileError('')
    const prepared = prepareFragmentShaderSource(code)
    if (prepared.error) {
      setCompileError(prepared.error)
      onErrorRef.current?.(prepared.error)
      return undefined
    }

    const gl = prepared.isEs3
      ? canvas.getContext('webgl2', { antialias: false, alpha: false, preserveDrawingBuffer: false })
      : (canvas.getContext('webgl2', { antialias: false, alpha: false, preserveDrawingBuffer: false })
        || canvas.getContext('webgl', { antialias: false, alpha: false, preserveDrawingBuffer: false }))

    if (!gl) {
      const msg = prepared.isEs3
        ? 'WebGL 2 is required to run #version 300 es shaders.'
        : 'WebGL is unavailable on this system.'
      setCompileError(msg)
      onErrorRef.current?.(msg)
      return undefined
    }

    const vert = compileShader(gl, gl.VERTEX_SHADER, prepared.vertexSource)
    if (vert.error) {
      setCompileError(vert.error)
      onErrorRef.current?.(vert.error)
      return undefined
    }
    const frag = compileShader(gl, gl.FRAGMENT_SHADER, prepared.fragmentSource)
    if (frag.error) {
      gl.deleteShader(vert.shader)
      setCompileError(frag.error)
      onErrorRef.current?.(frag.error)
      return undefined
    }

    const program = gl.createProgram()
    gl.attachShader(program, vert.shader)
    gl.attachShader(program, frag.shader)
    gl.linkProgram(program)
    gl.deleteShader(vert.shader)
    gl.deleteShader(frag.shader)

    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      const log = (gl.getProgramInfoLog(program) || 'Shader program link failed.').trim()
      gl.deleteProgram(program)
      setCompileError(log)
      onErrorRef.current?.(log)
      return undefined
    }

    gl.useProgram(program)

    const buffer = gl.createBuffer()
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer)
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW)
    const posLoc = gl.getAttribLocation(program, 'a_position')
    if (posLoc >= 0) {
      gl.enableVertexAttribArray(posLoc)
      gl.vertexAttribPointer(posLoc, 2, gl.FLOAT, false, 0, 0)
    }

    // 256x2 RGBA texture: row 0 = FFT spectrum, row 1 = time-domain waveform (Shadertoy iChannel0).
    const audioTex = gl.createTexture()
    const texData = new Uint8Array(AUDIO_TEX_WIDTH * 2 * 4)
    for (let i = 0; i < AUDIO_TEX_WIDTH * 2; i++) {
      texData[i * 4 + 3] = 255
    }
    gl.activeTexture(gl.TEXTURE0)
    gl.bindTexture(gl.TEXTURE_2D, audioTex)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, AUDIO_TEX_WIDTH, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, texData)

    const uniforms = {
      iResolution: gl.getUniformLocation(program, 'iResolution'),
      iTime: gl.getUniformLocation(program, 'iTime'),
      iTimeDelta: gl.getUniformLocation(program, 'iTimeDelta'),
      iFrame: gl.getUniformLocation(program, 'iFrame'),
      iMouse: gl.getUniformLocation(program, 'iMouse'),
      iChannel0: gl.getUniformLocation(program, 'iChannel0'),
      iChannelResolution: gl.getUniformLocation(program, 'iChannelResolution[0]'),
      iAudioLevel: gl.getUniformLocation(program, 'iAudioLevel'),
      iBass: gl.getUniformLocation(program, 'iBass'),
      iMid: gl.getUniformLocation(program, 'iMid'),
      iTreble: gl.getUniformLocation(program, 'iTreble'),
      u_resolution: gl.getUniformLocation(program, 'u_resolution'),
      u_time: gl.getUniformLocation(program, 'u_time'),
      u_audio: gl.getUniformLocation(program, 'u_audio'),
      u_bass: gl.getUniformLocation(program, 'u_bass'),
      u_mid: gl.getUniformLocation(program, 'u_mid'),
      u_treble: gl.getUniformLocation(program, 'u_treble'),
      beat: gl.getUniformLocation(program, 'beat'),
      energy: gl.getUniformLocation(program, 'energy'),
    }

    if (uniforms.iChannel0) gl.uniform1i(uniforms.iChannel0, 0)
    if (uniforms.iChannelResolution) {
      gl.uniform3fv(uniforms.iChannelResolution, new Float32Array([
        AUDIO_TEX_WIDTH, 2, 1,
        0, 0, 1,
        0, 0, 1,
        0, 0, 1,
      ]))
    }

    const syncSize = () => {
      const rect = canvas.getBoundingClientRect()
      const dpr = Math.min(window.devicePixelRatio || 1, MAX_DPR)
      const w = Math.max(1, Math.round(rect.width * dpr))
      const h = Math.max(1, Math.round(rect.height * dpr))
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w
        canvas.height = h
      }
      gl.viewport(0, 0, canvas.width, canvas.height)
    }
    syncSize()

    let visible = true
    const observer = new IntersectionObserver(([entry]) => { visible = entry.isIntersecting })
    observer.observe(canvas)
    const resizeObserver = new ResizeObserver(syncSize)
    resizeObserver.observe(canvas)

    let freqBuf = null
    let timeBuf = null
    let elapsed = 0
    let lastNow = performance.now()
    let frame = 0
    let smoothBass = 0
    let smoothMid = 0
    let smoothTreble = 0
    let smoothLevel = 0
    let prevBass = 0
    let beatValue = 0

    const drawFrame = (now, force = false) => {
      if (!visible && !force) return
      const dt = Math.min(0.1, Math.max(0, (now - lastNow) / 1000))
      lastNow = now
      if (!playingRef.current && !force) return

      elapsed += dt
      frame += 1

      const analyser = getAnalyser()
      if (analyser) {
        const count = analyser.frequencyBinCount
        if (!freqBuf || freqBuf.length !== count) {
          freqBuf = new Uint8Array(count)
          timeBuf = new Uint8Array(count)
        }
        analyser.getByteFrequencyData(freqBuf)
        analyser.getByteTimeDomainData(timeBuf)

        for (let i = 0; i < AUDIO_TEX_WIDTH; i++) {
          const srcIdx = Math.min(count - 1, Math.floor((i / AUDIO_TEX_WIDTH) * count))
          const f = freqBuf[srcIdx]
          const w = timeBuf[srcIdx]
          const row0 = i * 4
          texData[row0] = f
          texData[row0 + 1] = f
          texData[row0 + 2] = f
          const row1 = (AUDIO_TEX_WIDTH + i) * 4
          texData[row1] = w
          texData[row1 + 1] = w
          texData[row1 + 2] = w
        }
        gl.activeTexture(gl.TEXTURE0)
        gl.bindTexture(gl.TEXTURE_2D, audioTex)
        gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, AUDIO_TEX_WIDTH, 2, gl.RGBA, gl.UNSIGNED_BYTE, texData)

        const bassEnd = Math.max(2, Math.floor(count * 0.12))
        const midEnd = Math.max(bassEnd + 2, Math.floor(count * 0.45))
        let bSum = 0; let mSum = 0; let tSum = 0
        for (let i = 0; i < bassEnd; i++) bSum += freqBuf[i]
        for (let i = bassEnd; i < midEnd; i++) mSum += freqBuf[i]
        for (let i = midEnd; i < count; i++) tSum += freqBuf[i]

        const rawBass = bSum / (bassEnd * 255)
        const rawMid = mSum / (Math.max(1, midEnd - bassEnd) * 255)
        const rawTreble = tSum / (Math.max(1, count - midEnd) * 255)
        const rawLevel = (rawBass * 0.5 + rawMid * 0.35 + rawTreble * 0.15)

        smoothBass += (rawBass - smoothBass) * 0.32
        smoothMid += (rawMid - smoothMid) * 0.28
        smoothTreble += (rawTreble - smoothTreble) * 0.25
        smoothLevel += (rawLevel - smoothLevel) * 0.3

        const kick = Math.max(0, rawBass - prevBass)
        prevBass = rawBass
        beatValue = Math.max(beatValue * 0.86, Math.min(1, kick * 3.5))
      } else {
        smoothBass *= 0.9
        smoothMid *= 0.9
        smoothTreble *= 0.9
        smoothLevel *= 0.9
        beatValue *= 0.85
      }

      gl.useProgram(program)
      if (uniforms.iResolution) gl.uniform3f(uniforms.iResolution, canvas.width, canvas.height, 1)
      if (uniforms.u_resolution) gl.uniform2f(uniforms.u_resolution, canvas.width, canvas.height)
      if (uniforms.iTime) gl.uniform1f(uniforms.iTime, elapsed)
      if (uniforms.u_time) gl.uniform1f(uniforms.u_time, elapsed)
      if (uniforms.iTimeDelta) gl.uniform1f(uniforms.iTimeDelta, dt)
      if (uniforms.iFrame) gl.uniform1i(uniforms.iFrame, frame)
      if (uniforms.iMouse) gl.uniform4fv(uniforms.iMouse, mouseRef.current)
      if (uniforms.iAudioLevel) gl.uniform1f(uniforms.iAudioLevel, smoothLevel)
      if (uniforms.u_audio) gl.uniform1f(uniforms.u_audio, smoothLevel)
      if (uniforms.energy) gl.uniform1f(uniforms.energy, smoothLevel)
      if (uniforms.iBass) gl.uniform1f(uniforms.iBass, smoothBass)
      if (uniforms.u_bass) gl.uniform1f(uniforms.u_bass, smoothBass)
      if (uniforms.iMid) gl.uniform1f(uniforms.iMid, smoothMid)
      if (uniforms.u_mid) gl.uniform1f(uniforms.u_mid, smoothMid)
      if (uniforms.iTreble) gl.uniform1f(uniforms.iTreble, smoothTreble)
      if (uniforms.u_treble) gl.uniform1f(uniforms.u_treble, smoothTreble)
      if (uniforms.beat) gl.uniform1f(uniforms.beat, beatValue)

      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
    }

    // Draw an initial frame immediately so paused playback still shows the shader.
    drawFrame(performance.now(), true)
    const stop = animateWhileVisible(now => drawFrame(now, false))

    return () => {
      stop?.()
      observer.disconnect()
      resizeObserver.disconnect()
      try {
        gl.deleteTexture(audioTex)
        gl.deleteBuffer(buffer)
        gl.deleteProgram(program)
      } catch {}
    }
  }, [code, analyserVersion])

  const roundedClass = rounded ? 'rounded-xl' : ''

  return (
    <div className={`relative overflow-hidden bg-[#030305] ${roundedClass} ${className}`}>
      <canvas
        ref={canvasRef}
        aria-hidden="true"
        onPointerMove={(event) => {
          const rect = event.currentTarget.getBoundingClientRect()
          const dpr = Math.min(window.devicePixelRatio || 1, MAX_DPR)
          mouseRef.current[0] = (event.clientX - rect.left) * dpr
          mouseRef.current[1] = (rect.height - (event.clientY - rect.top)) * dpr
        }}
        className={`block h-full w-full bg-[#030305] ${roundedClass}`}
      />
      {compileError && (
        <div className={`absolute inset-0 flex flex-col items-center justify-center gap-2 bg-[#030305]/95 px-6 text-center ${roundedClass}`}>
          <p className="text-xs font-medium text-amber-300">
            {name ? t('GLSL shader error in {name}', { name }) : t('GLSL shader compile error')}
          </p>
          <pre className="max-h-40 max-w-lg overflow-auto whitespace-pre-wrap break-words rounded-lg border border-white/10 bg-black/50 p-3 text-left font-mono text-[11px] text-white/70">
            {compileError}
          </pre>
        </div>
      )}
    </div>
  )
}
