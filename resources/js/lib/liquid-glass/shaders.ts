/*
 * GLSL for the glass optics layer. Adapted from the Liquid Glass engine by Bilal Abdullah
 * Gürşen (MIT), https://github.com/bilalgursen/liquid-glass at commit
 * eb79ea775ff7f099145a2731c4468dc756337fbf (src/components/liquid-glass/engine.ts): the rounded
 * box SDF as is, and much simplified rim-line, top-reflection and fresnel terms. See
 * THIRD_PARTY_NOTICES.
 *
 * This layer does not refract: unlike upstream it never snapshots or samples the page behind
 * it. The live backdrop blur comes from CSS backdrop-filter; the shader only paints lighting
 * (rim, top reflection, specular, edge shade) over it, premultiplied.
 * TOP_GAIN, SPEC_GAIN and DARK_DIM bound the highlight over text: tests/ui-tokens-contrast.test.mjs
 * parses them to keep text on lit glass at WCAG AA.
 */

/** uStrength per glass level (highlight gain). */
export const FROSTED_STRENGTH = 0.6;
export const CLEAR_STRENGTH = 1;

export const GLASS_VERTEX_SHADER = `#version 300 es
in vec2 a;
void main() { gl_Position = vec4(a, 0.0, 1.0); }
`;

export const GLASS_FRAGMENT_SHADER = `#version 300 es
precision highp float;
uniform vec2 uSize;      // surface size, device px
uniform float uCanvasHeight; // shared canvas height, device px (gl_FragCoord is window space)
uniform float uRadius;   // corner radius, device px
uniform float uBevel;    // rim band width, device px
uniform float uStrength; // 1.0 = clear glass, 0.6 = frosted
uniform vec2 uLight;     // light position, 0..1 of the surface
uniform vec3 uTint;      // rim tint (theme)
uniform float uDark;     // 1.0 in dark theme
out vec4 outColor;

const float TOP_GAIN = 0.16;
const float SPEC_GAIN = 0.12;
const float DARK_DIM = 0.3;

float roundRect(vec2 p, vec2 b, float r) {
  vec2 q = abs(p) - b + r;
  return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void main() {
  vec2 frag = vec2(gl_FragCoord.x, uCanvasHeight - gl_FragCoord.y);
  vec2 p = frag - uSize * 0.5;
  float d = roundRect(p, uSize * 0.5, uRadius);
  if (d > 0.0) { outColor = vec4(0.0); return; }
  float edge = clamp(1.0 + d / uBevel, 0.0, 1.0);
  float rim = pow(edge, 3.0) * 0.55;
  float top = smoothstep(0.55, 0.0, frag.y / uSize.y) * TOP_GAIN;
  vec2 lp = uLight * uSize;
  float spec = exp(-dot(frag - lp, frag - lp) / (uSize.x * uSize.y * 0.05)) * SPEC_GAIN;
  float fresnel = pow(edge, 8.0) * 0.35;
  float light = (rim + top + spec) * uStrength * mix(1.0, DARK_DIM, uDark);
  float shade = fresnel * mix(0.18, 0.4, uDark);
  vec3 color = mix(vec3(1.0), uTint, 0.25) * light;
  float alpha = clamp(light + shade, 0.0, 0.85);
  outColor = vec4(color, alpha);
}
`;
