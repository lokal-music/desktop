import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import test from 'node:test'
import { createRequire } from 'node:module'
import {
  createInlineShaderVisualizer,
  customVisualizerKindFromPath,
  customVisualizerNameFromPath,
  getEnabledCustomVisualizers,
  isPlayableCustomVisualizer,
  isSupportedCustomShaderPath,
  isSupportedCustomVideoPath,
  isSupportedCustomVisualizerPath,
  mergeCustomVisualizers,
  normalizeCustomVisualizerFit,
  normalizeCustomVisualizers,
  normalizeVisualizerSource,
} from '../src/visualizers/customVisualizers.mjs'
import {
  DEFAULT_GLSL_TEMPLATE,
  isHlslSource,
  prepareFragmentShaderSource,
} from '../src/visualizers/glslShader.mjs'

const require = createRequire(import.meta.url)
const {
  isSupportedShaderFile,
  isSupportedVideoFile,
  isSupportedVisualizerFile,
  resolveCustomVisualizers,
  scanCustomVisualizerFolder,
} = require('../electron/ipc/customVisualizers.js')

test('supports video (.mp4, .mov, .webm, .m4v, .mkv, .ogv) and GLSL (.glsl, .frag, .fs, .fsh, .shader) extensions', () => {
  for (const file of [
    '/loops/Neon Tunnel.mp4',
    'C:\\VirtualDJ\\Visualizations\\Club_Loop.MOV',
    '/vj/shader.webm',
    '/vj/clip.M4V',
    '/vj/loop.mkv',
    '/vj/retro.ogv',
  ]) {
    assert.equal(isSupportedCustomVideoPath(file), true, file)
    assert.equal(isSupportedCustomVisualizerPath(file), true, file)
    assert.equal(customVisualizerKindFromPath(file), 'video', file)
    assert.equal(isSupportedVideoFile(file), true, file)
    assert.equal(isSupportedVisualizerFile(file), true, file)
  }

  for (const file of [
    '/shaders/plasma.glsl',
    'C:\\VirtualDJ\\Shaders\\Spectrum.FRAG',
    '/shaders/isf_tunnel.fs',
    '/shaders/rings.fsh',
    '/shaders/pulse.shader',
  ]) {
    assert.equal(isSupportedCustomShaderPath(file), true, file)
    assert.equal(isSupportedCustomVisualizerPath(file), true, file)
    assert.equal(customVisualizerKindFromPath(file), 'shader', file)
    assert.equal(isSupportedShaderFile(file), true, file)
    assert.equal(isSupportedVisualizerFile(file), true, file)
  }

  for (const file of ['/img/cover.png', '/audio/song.mp3', '/notes/readme.txt', '']) {
    assert.equal(isSupportedCustomVisualizerPath(file), false, file)
    assert.equal(isSupportedVisualizerFile(file), false, file)
  }
})

test('extracts clean display names from POSIX and Windows paths', () => {
  assert.equal(customVisualizerNameFromPath('/Users/dj/VirtualDJ/Neon Pulse.mov'), 'Neon Pulse')
  assert.equal(customVisualizerNameFromPath('D:\\VJ Loops\\Laser_Grid_4K.MP4'), 'Laser_Grid_4K')
  assert.equal(customVisualizerNameFromPath('/shaders/audio_rings.frag'), 'audio_rings')
})

test('normalizes saved videos, shader files, and inline GLSL shaders without duplicates', () => {
  assert.deepEqual(normalizeCustomVisualizers(undefined), [])
  assert.deepEqual(normalizeCustomVisualizers('{bad json'), [])

  const inline = createInlineShaderVisualizer({
    id: 'cv_glsl_test',
    name: 'My Inline Ring',
    code: DEFAULT_GLSL_TEMPLATE,
  })
  const raw = JSON.stringify([
    { path: '/loops/Tunnel.mp4', enabled: true },
    { path: '/loops/Tunnel.mp4', name: 'Duplicate' },
    { path: 'C:\\VDJ\\Pulse.MOV', enabled: false },
    { path: 'c:/vdj/pulse.mov', name: 'Windows case dup' },
    { path: '/shaders/wave.glsl', enabled: true },
    inline,
    { path: '/notes/not-a-video.txt' },
    42,
  ])

  const normalized = normalizeCustomVisualizers(raw)
  assert.equal(normalized.length, 4)
  assert.equal(normalized[0].kind, 'video')
  assert.equal(normalized[0].ext, 'mp4')
  assert.equal(normalized[1].kind, 'video')
  assert.equal(normalized[1].enabled, false)
  assert.equal(normalized[2].kind, 'shader')
  assert.equal(normalized[2].ext, 'glsl')
  assert.equal(normalized[3].kind, 'shader')
  assert.equal(normalized[3].inline, true)
  assert.equal(normalized[3].name, 'My Inline Ring')
  assert.equal(isPlayableCustomVisualizer(normalized[3]), true)

  const enabledOnly = getEnabledCustomVisualizers(raw)
  assert.equal(enabledOnly.length, 3)
})

test('merges newly added custom visualizers without duplicating existing entries or losing flags', () => {
  const existing = [
    { id: 'cv_1', name: 'My Favorite Loop', path: '/loops/a.mp4', enabled: false },
  ]
  const incoming = [
    { path: '/loops/a.mp4', name: 'a', enabled: true },
    { path: '/loops/b.mov', name: 'b', enabled: true },
    { path: '/shaders/c.glsl', name: 'c', enabled: true },
  ]
  const merged = mergeCustomVisualizers(existing, incoming)
  assert.equal(merged.length, 3)
  assert.equal(merged[0].name, 'My Favorite Loop')
  assert.equal(merged[0].enabled, false)
  assert.equal(merged[1].kind, 'video')
  assert.equal(merged[2].kind, 'shader')
  assert.equal(merged[2].ext, 'glsl')
})

test('visualizer source falls back safely to milkdrop when no custom visualizers are enabled', () => {
  assert.equal(normalizeVisualizerSource('custom', false), 'milkdrop')
  assert.equal(normalizeVisualizerSource('mixed', false), 'milkdrop')
  assert.equal(normalizeVisualizerSource('custom', true), 'custom')
  assert.equal(normalizeVisualizerSource('mixed', true), 'mixed')
  assert.equal(normalizeVisualizerSource('milkdrop', true), 'milkdrop')
  assert.equal(normalizeVisualizerSource('unknown', true), 'milkdrop')
  assert.equal(normalizeCustomVisualizerFit('contain'), 'contain')
  assert.equal(normalizeCustomVisualizerFit('cover'), 'cover')
  assert.equal(normalizeCustomVisualizerFit('stretch'), 'cover')
})

test('prepares Shadertoy mainImage, raw GLSL ES 1.00, and WebGL2 ES 3.00 shaders without duplicate uniforms', () => {
  assert.ok(prepareFragmentShaderSource('').error)

  const st = prepareFragmentShaderSource(DEFAULT_GLSL_TEMPLATE)
  assert.equal(st.isEs3, false)
  assert.equal(st.usesMainImage, true)
  assert.match(st.fragmentSource, /precision highp float;/)
  assert.match(st.fragmentSource, /uniform sampler2D iChannel0;/)
  assert.match(st.fragmentSource, /uniform float iBass;/)
  assert.match(st.fragmentSource, /mainImage\(color, gl_FragCoord\.xy\);/)

  const rawMain = prepareFragmentShaderSource(`
    precision mediump float;
    uniform float iTime;
    uniform vec2 u_resolution;
    void main() {
      gl_FragColor = vec4(sin(iTime), 0.2, 0.5, 1.0);
    }
  `)
  assert.equal(rawMain.usesMainImage, false)
  assert.equal((rawMain.fragmentSource.match(/\buniform\s+float\s+iTime\b/g) || []).length, 1)
  assert.equal((rawMain.fragmentSource.match(/\buniform\s+vec2\s+u_resolution\b/g) || []).length, 1)
  assert.equal((rawMain.fragmentSource.match(/\bprecision\s+(?:lowp|mediump|highp)\s+float\s*;/g) || []).length, 1)

  const es3 = prepareFragmentShaderSource(`#version 300 es
    void mainImage(out vec4 fragColor, in vec2 fragCoord) {
      fragColor = vec4(1.0);
    }
  `)
  assert.equal(es3.isEs3, true)
  assert.ok(es3.fragmentSource.startsWith('#version 300 es\n'))
  assert.ok(es3.vertexSource.startsWith('#version 300 es\n'))
  assert.match(es3.fragmentSource, /out vec4 lokal_fragColor;/)
})

test('scans a folder recursively for videos + GLSL shaders and resolves file URLs and shader source', () => {
  const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'lokal-custom-viz-'))
  try {
    const subDir = path.join(tmpRoot, 'VirtualDJ Pack')
    const hiddenDir = path.join(tmpRoot, '.hidden')
    fs.mkdirSync(subDir, { recursive: true })
    fs.mkdirSync(hiddenDir, { recursive: true })

    const mp4File = path.join(tmpRoot, '01 Intro #1.mp4')
    const movFile = path.join(subDir, '02 Laser Loop.MOV')
    const glslFile = path.join(subDir, '03 Plasma.glsl')
    const txtFile = path.join(tmpRoot, 'readme.txt')
    const hiddenVideo = path.join(hiddenDir, 'ignored.mp4')

    fs.writeFileSync(mp4File, 'stub-mp4')
    fs.writeFileSync(movFile, 'stub-mov')
    fs.writeFileSync(glslFile, DEFAULT_GLSL_TEMPLATE)
    fs.writeFileSync(txtFile, 'ignore me')
    fs.writeFileSync(hiddenVideo, 'ignore hidden')

    const scanned = scanCustomVisualizerFolder(tmpRoot)
    assert.equal(scanned.length, 3)
    assert.deepEqual(
      scanned.map(item => item.name),
      ['01 Intro #1', '02 Laser Loop', '03 Plasma'],
    )
    assert.equal(scanned[0].kind, 'video')
    assert.equal(scanned[0].ext, 'mp4')
    assert.ok(scanned[0].fileUrl.startsWith('file://'))
    assert.ok(scanned[0].fileUrl.includes('%231.mp4'))
    assert.equal(scanned[1].kind, 'video')
    assert.equal(scanned[1].ext, 'mov')
    assert.equal(scanned[2].kind, 'shader')
    assert.equal(scanned[2].ext, 'glsl')
    assert.match(scanned[2].code, /mainImage/)

    const missingPath = path.join(tmpRoot, 'deleted.mov')
    const inlineShader = createInlineShaderVisualizer({ id: 'cv_inline_1', name: 'Pasted', code: 'void main(){gl_FragColor=vec4(1.0);}' })
    const resolved = resolveCustomVisualizers([
      { id: scanned[0].id, name: scanned[0].name, path: mp4File, enabled: true },
      { id: scanned[2].id, name: scanned[2].name, path: glslFile, enabled: true },
      inlineShader,
      { name: 'Deleted Loop', path: missingPath, enabled: true },
    ])
    assert.equal(resolved.length, 4)
    assert.equal(resolved[0].exists, true)
    assert.equal(resolved[0].kind, 'video')
    assert.equal(resolved[1].exists, true)
    assert.equal(resolved[1].kind, 'shader')
    assert.match(resolved[1].code, /mainImage/)
    assert.equal(resolved[2].exists, true)
    assert.equal(resolved[2].inline, true)
    assert.equal(resolved[2].kind, 'shader')
    assert.equal(resolved[3].exists, false)
  } finally {
    fs.rmSync(tmpRoot, { recursive: true, force: true })
  }
})

test('transpiles ANGLE-translated HLSL dumps into valid GLSL ES 3.00', () => {
  const angleDump = `
// INITIAL HLSL BEGIN
#pragma warning( disable: 3081 )
struct rm__sGamePad_0 { float4 _ustick[2]; };
// INITIAL HLSL END
// COMPILER INPUT HLSL BEGIN
struct PS_INPUT { float4 dx_Position : SV_Position; };
#pragma pack_matrix(row_major)
struct rm__sGamePad_0 { float4 _ustick[2]; };
float2x2 mat2_ctor_float4(float4 x0) { return float2x2(x0); }
uniform float3 _uiResolution : register(c0);
uniform float _uiTime : register(c1);
static float4 out_outColor = {0, 0, 0, 0};
static float4 gl_FragCoord = float4(0, 0, 0, 0);
cbuffer DriverConstants : register(b1) { float4 dx_ViewCoords : packoffset(c1); };
#define GL_USES_FRAG_COORD
float atan_emu(float y, float x) { if(x == 0 && y == 0) x = 1; return atan2(y, x); }
;
static float _tB_1 = {0};
void f_mainImage_float4(inout float4 _to_1, in float2 _tF_1);
struct PS_OUTPUT { float4 out_outColor : SV_TARGET0; };
PS_OUTPUT generateOutput() { PS_OUTPUT output; output.out_outColor = out_outColor; return output; }
PS_OUTPUT main(PS_INPUT input) {
  float4 _tc = {0, 0, 0, 0};
  f_mainImage_float4(_tc, gl_FragCoord.xy);
  out_outColor = _tc;
  return generateOutput();
}
void f_mainImage_float4(inout float4 _to_1, in float2 _tF_1) {
  float3 _v = {0, 0, 0};
  float _f = {0};
  float2x2 _m = mat2_ctor_float4(float4(1.0, 0.0, 0.0, 1.0));
  float2 _p = mul(transpose(_m), _tF_1 / _uiResolution.xy);
  _f = frac(lerp(_p.x, _p.y, 0.5) + _uiTime + _tB_1);
  _to_1 = float4(_v + _f, 1.0);
}
// COMPILER INPUT HLSL END
`
  assert.equal(isHlslSource(angleDump), true)
  const prepared = prepareFragmentShaderSource(angleDump)
  assert.equal(prepared.isEs3, true)
  assert.equal(prepared.transpiledFromHlsl, true)
  assert.ok(prepared.fragmentSource.startsWith('#version 300 es\n'))
  assert.doesNotMatch(prepared.fragmentSource, /#pragma\b/)
  assert.doesNotMatch(prepared.fragmentSource, /#define\s+GL_/)
  assert.doesNotMatch(prepared.fragmentSource, /\bfloat[234](?:x[234])?\b/)
  assert.doesNotMatch(prepared.fragmentSource, /\bcbuffer\b/)
  assert.doesNotMatch(prepared.fragmentSource, /\bPS_OUTPUT\b/)
  assert.doesNotMatch(prepared.fragmentSource, /\bmul\s*\(/)
  assert.doesNotMatch(prepared.fragmentSource, /\blerp\s*\(/)
  assert.doesNotMatch(prepared.fragmentSource, /\bfrac\s*\(/)
  assert.doesNotMatch(prepared.fragmentSource, /\batan2\s*\(/)
  assert.doesNotMatch(prepared.fragmentSource, /rm__sGamePad_0/)
  assert.match(prepared.fragmentSource, /#define _uiResolution iResolution/)
  assert.match(prepared.fragmentSource, /#define _uiTime iTime/)
  assert.match(prepared.fragmentSource, /mat2\(x0\.x, x0\.y, x0\.z, x0\.w\)/)
  assert.match(prepared.fragmentSource, /f_mainImage_float4\(_lokal_color, gl_FragCoord\.xy\);/)
})
