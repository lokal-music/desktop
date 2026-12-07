export const DEFAULT_GLSL_TEMPLATE = `// Audio-reactive Shadertoy-style GLSL visualizer
// Built-in uniforms: iResolution, iTime, iChannel0 (FFT + waveform),
// iBass, iMid, iTreble, iAudioLevel, beat, energy
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
  vec2 uv = (fragCoord - 0.5 * iResolution.xy) / max(iResolution.y, 1.0);
  float r = length(uv);
  float a = atan(uv.y, uv.x);
  float wave = sin(a * 6.0 + iTime * 2.0) * 0.12 * (0.35 + iBass * 1.4);
  float ring = smoothstep(0.025, 0.0, abs(r - (0.32 + wave + iAudioLevel * 0.18)));
  float glow = 0.04 / (abs(r - (0.32 + wave)) + 0.035);
  vec3 col = 0.5 + 0.5 * cos(iTime * 0.8 + uv.xyx + vec3(0.0, 2.0, 4.0));
  col *= (ring * 1.2 + glow * (0.45 + iTreble * 0.8));
  fragColor = vec4(col, 1.0);
}
`

export const VERTEX_SHADER_ES1 = `attribute vec2 a_position;
void main() {
  gl_Position = vec4(a_position, 0.0, 1.0);
}
`

export const VERTEX_SHADER_ES3 = `#version 300 es
in vec2 a_position;
void main() {
  gl_Position = vec4(a_position, 0.0, 1.0);
}
`

const STANDARD_UNIFORMS = [
  ['iResolution', 'uniform vec3 iResolution;'],
  ['iTime', 'uniform float iTime;'],
  ['iTimeDelta', 'uniform float iTimeDelta;'],
  ['iFrame', 'uniform int iFrame;'],
  ['iMouse', 'uniform vec4 iMouse;'],
  ['iChannel0', 'uniform sampler2D iChannel0;'],
  ['iChannelResolution', 'uniform vec3 iChannelResolution[4];'],
  ['iAudioLevel', 'uniform float iAudioLevel;'],
  ['iBass', 'uniform float iBass;'],
  ['iMid', 'uniform float iMid;'],
  ['iTreble', 'uniform float iTreble;'],
  ['u_resolution', 'uniform vec2 u_resolution;'],
  ['u_time', 'uniform float u_time;'],
  ['u_audio', 'uniform float u_audio;'],
  ['u_bass', 'uniform float u_bass;'],
  ['u_mid', 'uniform float u_mid;'],
  ['u_treble', 'uniform float u_treble;'],
  ['beat', 'uniform float beat;'],
  ['energy', 'uniform float energy;'],
]

function stripComments(source) {
  return source
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/\/\/[^\n]*/g, '')
}

function hasUniformDeclaration(strippedSource, name) {
  const re = new RegExp(`\\buniform\\s+\\w+(?:\\s+\\w+)?\\s+${name}\\b`)
  return re.test(strippedSource)
}

function hasPrecisionDeclaration(strippedSource) {
  return /\bprecision\s+(?:lowp|mediump|highp)\s+float\s*;/.test(strippedSource)
}

function hasMainImage(strippedSource) {
  return /\bvoid\s+mainImage\s*\(/.test(strippedSource)
}

function hasMain(strippedSource) {
  return /\bvoid\s+main\s*\(\s*(?:void\s*)?\)/.test(strippedSource)
}

/**
 * Prepare user-supplied GLSL fragment shader source for WebGL compilation.
 * Supports Shadertoy (`mainImage`), raw GLSL ES 1.00 (`void main()`), and
 * explicit `#version 300 es` fragment shaders.
 */
export function prepareFragmentShaderSource(rawSource) {
  const source = String(rawSource || '').replace(/^\uFEFF/, '').trim()
  if (!source) {
    return { error: 'Shader source is empty.' }
  }

  const versionMatch = source.match(/^\s*(#version\s+[^\r\n]+)/)
  const isEs3 = Boolean(versionMatch && /\b300\s+es\b/i.test(versionMatch[1]))
  const body = versionMatch ? source.slice(versionMatch[0].length).trimStart() : source
  const stripped = stripComments(body)

  const headerLines = []
  if (isEs3) headerLines.push('#version 300 es')
  if (!hasPrecisionDeclaration(stripped)) headerLines.push('precision highp float;')

  for (const [name, decl] of STANDARD_UNIFORMS) {
    if (!hasUniformDeclaration(stripped, name)) {
      headerLines.push(decl)
    }
  }

  const usesMainImage = hasMainImage(stripped) && !hasMain(stripped)
  if (isEs3 && usesMainImage && !/\bout\s+vec4\s+lokal_fragColor\b/.test(stripped)) {
    headerLines.push('out vec4 lokal_fragColor;')
  }

  const footer = usesMainImage
    ? (isEs3
      ? '\nvoid main() {\n  vec4 color = vec4(0.0, 0.0, 0.0, 1.0);\n  mainImage(color, gl_FragCoord.xy);\n  lokal_fragColor = color;\n}\n'
      : '\nvoid main() {\n  vec4 color = vec4(0.0, 0.0, 0.0, 1.0);\n  mainImage(color, gl_FragCoord.xy);\n  gl_FragColor = color;\n}\n')
    : ''

  const fragmentSource = `${headerLines.join('\n')}\n${body}${footer}`
  return {
    isEs3,
    usesMainImage,
    vertexSource: isEs3 ? VERTEX_SHADER_ES3 : VERTEX_SHADER_ES1,
    fragmentSource,
  }
}
