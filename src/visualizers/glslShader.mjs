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

const ANGLE_UNIFORM_MAP = {
  _uiResolution: 'iResolution',
  _uiTime: 'iTime',
  _uiTimeDelta: 'iTimeDelta',
  _uiFrame: 'iFrame',
  _uiMouse: 'iMouse',
  _uiChannel0: 'iChannel0',
  _uiChannelResolution: 'iChannelResolution',
  _uiAudioLevel: 'iAudioLevel',
  _uiBass: 'iBass',
  _uiMid: 'iMid',
  _uiTreble: 'iTreble',
}

const HLSL_TYPE_MAP = {
  float2: 'vec2',
  float3: 'vec3',
  float4: 'vec4',
  int2: 'ivec2',
  int3: 'ivec3',
  int4: 'ivec4',
  uint2: 'uvec2',
  uint3: 'uvec3',
  uint4: 'uvec4',
  bool2: 'bvec2',
  bool3: 'bvec3',
  bool4: 'bvec4',
  float2x2: 'mat2',
  float3x3: 'mat3',
  float4x4: 'mat4',
}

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
 * Detect HLSL or ANGLE-translated HLSL dumps (e.g. from Chrome/Shadertoy/VirtualDJ).
 */
export function isHlslSource(source) {
  const text = String(source || '')
  if (/\/\/\s*(?:INITIAL|COMPILER INPUT)\s+HLSL\s+BEGIN/i.test(text)) return true
  if (/#pragma\s+(?:pack_matrix|warning)\b/i.test(text)) return true
  if (/\bcbuffer\s+\w+/i.test(text)) return true
  if (/:\s*(?:SV_TARGET\d*|SV_Position|register\s*\()/i.test(text)) return true
  return /\b(?:float[234](?:x[234])?|int[234]|uint[234])\b/.test(stripComments(text))
}

function removeBraceBlock(text, startPattern) {
  let result = text
  while (true) {
    const match = startPattern.exec(result)
    if (!match) break
    const braceStart = result.indexOf('{', match.index)
    if (braceStart < 0) break
    let depth = 0
    let end = braceStart
    for (; end < result.length; end++) {
      if (result[end] === '{') depth++
      else if (result[end] === '}') {
        depth--
        if (depth === 0) {
          end++
          break
        }
      }
    }
    while (end < result.length && (result[end] === ';' || result[end] === ' ' || result[end] === '\t')) {
      if (result[end] === ';') {
        end++
        break
      }
      end++
    }
    result = result.slice(0, match.index) + '\n' + result.slice(end)
  }
  return result
}

function replaceMulCalls(source) {
  let text = source
  let searchFrom = 0
  while (true) {
    const slice = text.slice(searchFrom)
    const match = /\bmul\s*\(/.exec(slice)
    if (!match) break
    const callStart = searchFrom + match.index
    const openParen = callStart + match[0].length - 1
    let depth = 0
    let commaIndex = -1
    let closeParen = -1
    for (let i = openParen; i < text.length; i++) {
      const ch = text[i]
      if (ch === '(') depth++
      else if (ch === ')') {
        depth--
        if (depth === 0) {
          closeParen = i
          break
        }
      } else if (ch === ',' && depth === 1 && commaIndex < 0) {
        commaIndex = i
      }
    }
    if (commaIndex < 0 || closeParen < 0) {
      searchFrom = openParen + 1
      continue
    }
    const left = replaceMulCalls(text.slice(openParen + 1, commaIndex).trim())
    const right = replaceMulCalls(text.slice(commaIndex + 1, closeParen).trim())
    const replacement = `((${left}) * (${right}))`
    text = text.slice(0, callStart) + replacement + text.slice(closeParen + 1)
    searchFrom = callStart + replacement.length
  }
  return text
}

function ensureFloatLiteral(expr) {
  const trimmed = expr.trim()
  if (/^[+-]?\d+$/.test(trimmed)) return `${trimmed}.0`
  return trimmed
}

/**
 * Transpile HLSL / ANGLE-translated HLSL fragment shaders into GLSL ES 3.00.
 */
export function transpileHlslToGlslEs3(rawSource) {
  let text = String(rawSource || '').replace(/^\uFEFF/, '').replace(/\r\n/g, '\n')

  // ANGLE debug dumps include both INITIAL HLSL and COMPILER INPUT HLSL sections.
  const compilerMatch = text.match(/\/\/\s*COMPILER INPUT HLSL BEGIN\s*([\s\S]*?)(?:\/\/\s*COMPILER INPUT HLSL END|$)/i)
  if (compilerMatch) {
    text = compilerMatch[1]
  } else {
    const initialMatch = text.match(/\/\/\s*INITIAL HLSL BEGIN\s*([\s\S]*?)(?:\/\/\s*INITIAL HLSL END|$)/i)
    if (initialMatch) text = initialMatch[1]
  }

  // Strip HLSL pragmas, reserved GL_* macros, ANGLE placeholders, cbuffer blocks, and PS_INPUT/PS_OUTPUT boilerplate.
  text = text.replace(/^\s*#pragma\b[^\n]*$/gm, '')
  text = text.replace(/^\s*#define\s+GL_\w+[^\n]*$/gm, '')
  text = text.replace(/^\s*@@[^\n]*@@\s*$/gm, '')
  text = removeBraceBlock(text, /\bcbuffer\s+\w+[^{]*\{/)
  text = removeBraceBlock(text, /\bstruct\s+PS_INPUT\b[^{]*\{/)
  text = removeBraceBlock(text, /\bstruct\s+PS_OUTPUT\b[^{]*\{/)
  text = removeBraceBlock(text, /\bPS_OUTPUT\s+generateOutput\s*\([^)]*\)\s*\{/)

  // Capture ANGLE entry function call (e.g. f_mainImage_float4) before removing PS_OUTPUT main.
  let entryCallName = ''
  const mainBlockMatch = /\bPS_OUTPUT\s+main\s*\([^)]*\)\s*\{/.exec(text)
  if (mainBlockMatch) {
    const braceStart = text.indexOf('{', mainBlockMatch.index)
    let depth = 0
    let end = braceStart
    for (; end < text.length; end++) {
      if (text[end] === '{') depth++
      else if (text[end] === '}') {
        depth--
        if (depth === 0) {
          end++
          break
        }
      }
    }
    const mainBody = text.slice(braceStart, end)
    const entryMatch = mainBody.match(/\b(f_mainImage\w*)\s*\(\s*\w+\s*,\s*gl_FragCoord\.xy\s*\)/)
    if (entryMatch) entryCallName = entryMatch[1]
    text = text.slice(0, mainBlockMatch.index) + '\n' + text.slice(end)
  }

  // Remove ANGLE's synthetic out_outColor and gl_FragCoord static globals.
  text = text.replace(/^\s*static\s+float4\s+(?:out_outColor|gl_FragCoord)\s*=\s*[^;]+;\s*$/gm, '')

  // Map ANGLE uniform declarations (`uniform float3 _uiResolution : register(c0);`) to standard uniforms.
  const aliasDefines = []
  text = text.replace(/^\s*uniform\s+([\w]+)\s+(\w+)\s*(?::\s*register\s*\([^)]*\))?\s*;\s*$/gm, (full, type, name) => {
    if (ANGLE_UNIFORM_MAP[name]) {
      aliasDefines.push(`#define ${name} ${ANGLE_UNIFORM_MAP[name]}`)
      return ''
    }
    return `uniform ${type} ${name};`
  })

  // Remove remaining HLSL register/packoffset/semantic annotations.
  text = text.replace(/\s*:\s*(?:register|packoffset)\s*\([^)]*\)/gi, '')
  text = text.replace(/\bstatic\s+/g, '')

  // Fix ANGLE's atan_emu float/int comparison (`if(x == 0 && y == 0) x = 1;`).
  text = text.replace(
    /if\s*\(\s*x\s*==\s*0\s*&&\s*y\s*==\s*0\s*\)\s*x\s*=\s*1\s*;/g,
    'if (x == 0.0 && y == 0.0) x = 1.0;',
  )

  // Fix ANGLE's mat2_ctor_float4 (`return float2x2(x0);` is invalid in GLSL ES 3.00).
  text = text.replace(
    /\bfloat2x2\s+mat2_ctor_float4\s*\(\s*float4\s+(\w+)\s*\)\s*\{\s*return\s+float2x2\s*\(\s*\1\s*\)\s*;\s*\}/g,
    'mat2 mat2_ctor_float4(vec4 $1) { return mat2($1.x, $1.y, $1.z, $1.w); }',
  )

  // Convert HLSL brace initializers:
  //   float x = {0}; -> float x = 0.0;
  //   int i = {1}; -> int i = 1;
  //   float3 v = {0, 0, 0}; -> vec3 v = vec3(0, 0, 0);
  text = text.replace(/\bfloat\s+(\w+)\s*=\s*\{\s*([^{}]+?)\s*\}/g, (_, name, val) => `float ${name} = ${ensureFloatLiteral(val)}`)
  text = text.replace(/\b(int|uint|bool)\s+(\w+)\s*=\s*\{\s*([^{}]+?)\s*\}/g, '$1 $2 = $3')
  text = text.replace(
    /\b(float[234]|int[234]|uint[234]|bool[234])\s+(\w+)\s*=\s*\{\s*([^{}]+?)\s*\}/g,
    (_, type, name, args) => `${HLSL_TYPE_MAP[type]} ${name} = ${HLSL_TYPE_MAP[type]}(${args})`,
  )

  // Convert HLSL vector/matrix types to GLSL types.
  text = text.replace(
    /\b(float[234](?:x[234])?|int[234]|uint[234]|bool[234])\b/g,
    match => HLSL_TYPE_MAP[match] || match,
  )

  // Convert HLSL built-in functions to GLSL equivalents.
  text = text.replace(/\bfrac\s*\(/g, 'fract(')
  text = text.replace(/\blerp\s*\(/g, 'mix(')
  text = text.replace(/\batan2\s*\(/g, 'atan(')
  text = text.replace(/\brsqrt\s*\(/g, 'inversesqrt(')
  text = text.replace(/\bddx\s*\(/g, 'dFdx(')
  text = text.replace(/\bddy\s*\(/g, 'dFdy(')

  const usesSaturate = /\bsaturate\s*\(/.test(text)
  if (usesSaturate) {
    text = text.replace(/\bsaturate\s*\(/g, 'lokal_saturate(')
  }

  // Convert HLSL mul(a, b) calls (including nested calls) to ((a) * (b)).
  text = replaceMulCalls(text)

  // GLSL ES 3.00 reserves identifiers containing consecutive underscores (`__`).
  text = text.replace(/([A-Za-z0-9_])__+([A-Za-z0-9_])/g, '$1_$2')

  // Remove standalone empty semicolon lines (invalid at global scope in GLSL ES 3.00).
  text = text.replace(/^\s*;\s*$/gm, '')

  // Fallback: detect f_mainImage_* declaration if PS_OUTPUT main was absent.
  if (!entryCallName) {
    const declMatch = text.match(/\bvoid\s+(f_mainImage\w*)\s*\(\s*(?:in|out|inout)?\s*vec4\b/)
    if (declMatch) entryCallName = declMatch[1]
  }

  const helpers = []
  if (aliasDefines.length) helpers.push(...aliasDefines)
  if (usesSaturate) {
    helpers.push(
      'float lokal_saturate(float x) { return clamp(x, 0.0, 1.0); }',
      'vec2 lokal_saturate(vec2 x) { return clamp(x, 0.0, 1.0); }',
      'vec3 lokal_saturate(vec3 x) { return clamp(x, 0.0, 1.0); }',
      'vec4 lokal_saturate(vec4 x) { return clamp(x, 0.0, 1.0); }',
    )
  }

  let footer = ''
  if (entryCallName) {
    footer = `\nvoid main() {\n  vec4 _lokal_color = vec4(0.0, 0.0, 0.0, 1.0);\n  ${entryCallName}(_lokal_color, gl_FragCoord.xy);\n  lokal_fragColor = vec4(_lokal_color.rgb, 1.0);\n}\n`
  }

  return {
    body: `${helpers.length ? `${helpers.join('\n')}\n` : ''}${text.trim()}${footer}`,
    needsFragColorOut: Boolean(entryCallName),
  }
}

/**
 * Prepare user-supplied GLSL (or HLSL / ANGLE-translated HLSL) fragment shader
 * source for WebGL compilation.
 * Supports Shadertoy (`mainImage`), raw GLSL ES 1.00 (`void main()`),
 * explicit `#version 300 es`, and HLSL/ANGLE HLSL shaders.
 */
export function prepareFragmentShaderSource(rawSource) {
  const source = String(rawSource || '').replace(/^\uFEFF/, '').trim()
  if (!source) {
    return { error: 'Shader source is empty.' }
  }

  if (isHlslSource(source)) {
    const transpiled = transpileHlslToGlslEs3(source)
    const stripped = stripComments(transpiled.body)
    const headerLines = ['#version 300 es', 'precision highp float;']
    for (const [name, decl] of STANDARD_UNIFORMS) {
      if (!hasUniformDeclaration(stripped, name)) {
        headerLines.push(decl)
      }
    }
    const usesMainImage = hasMainImage(stripped) && !hasMain(stripped)
    if ((transpiled.needsFragColorOut || usesMainImage) && !/\bout\s+vec4\s+lokal_fragColor\b/.test(stripped)) {
      headerLines.push('out vec4 lokal_fragColor;')
    }
    const footer = usesMainImage
      ? '\nvoid main() {\n  vec4 color = vec4(0.0, 0.0, 0.0, 1.0);\n  mainImage(color, gl_FragCoord.xy);\n  lokal_fragColor = color;\n}\n'
      : ''
    return {
      isEs3: true,
      transpiledFromHlsl: true,
      usesMainImage,
      vertexSource: VERTEX_SHADER_ES3,
      fragmentSource: `${headerLines.join('\n')}\n${transpiled.body}${footer}`,
    }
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
    transpiledFromHlsl: false,
    usesMainImage,
    vertexSource: isEs3 ? VERTEX_SHADER_ES3 : VERTEX_SHADER_ES1,
    fragmentSource,
  }
}
