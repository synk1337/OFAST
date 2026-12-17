# Materials (`.vmat_c`) and how OFAST turns them into Unreal materials

OFAST's code: `crates/ofast-core/src/export/gltf.rs` (glTF materials) and `tools/unreal/import_map.py`
(Unreal post-processing). Knowledge from ValveResourceFormat's shaders (MIT), checked against CS2 screenshots.

## What a compiled material holds

The `DATA` block (KV3) has `m_shaderName` and parameter lists: `m_textureParams` (`m_name` → `m_pValue`
resource), `m_intParams` (`F_*` feature flags and `g_n*`), `m_floatParams` (`g_fl*`), `m_vectorParams` (`g_v*`).
OFAST keeps the shader name, textures and floats in the glTF material's `extras.ofast`.

## Channel conventions of CS2 (`csgo_*`) shaders

These were the source of the "missing textures" and the blue-grey mirror walls in the first de_mirage exports:

| Texture | Channels |
|---|---|
| `g_tColor` | RGB colour. **Alpha is a mask, not opacity**, unless `F_TRANSLUCENT` / `F_ALPHA_TEST` / overlay. On an opaque `csgo_complex` with `F_METALNESS_TEXTURE` and no `g_tMetalness`, **alpha is metalness** (below). |
| `g_tNormal`, `g_tLayer*NormalRoughness` | **Hemi-octahedral normal in RG, roughness in B** — except where the material keeps roughness elsewhere (below): then the texture is two-channel BC5 and has no B. |
| `g_tAnisoGloss` | roughness along two surface directions in R and G (anisotropic roughness; the normal map is then BC5). OFAST writes their mean. |
| `g_tMetalness` | **Metalness in G**. R is roughness only for `csgo_weapon` (otherwise retro-reflectivity); B is a cloth mask on characters. |
| no `g_tMetalness` | uniform `g_flMetalness`, except `csgo_complex` with `F_METALNESS_TEXTURE`: `g_tColor` A when opaque. |

glTF wants roughness in G and metalness in B of one texture, so OFAST assembles that texture from the channels
above (sampling the smaller source at the larger size).

**`csgo_complex`'s metalness in the colour's alpha** (2026-11-03). With `F_METALNESS_TEXTURE` the shader reads
metalness from `g_tMetalness` G only when the material is alpha-tested or translucent, whose colour alpha is taken;
otherwise from `g_tColor` A (Source 2 Viewer's `csgo/csgo_complex.frag.slang`), and the material has no
`g_tMetalness` at all. 215 materials on de_nuke, de_dust2, de_mirage, de_inferno, de_anubis and de_vertigo are such
(12 others have a `g_tMetalness`). OFAST read neither and made them non-metals: de_nuke's stainless sink
(`nuke_sink_color`: alpha 1 on 98 % of it, its colour a steel's bright reflectance, 0.74 linear) rendered white where
CS2's is grey steel reflecting a dim room. The two `csgo_simple` materials with the flag (de_inferno's door fittings
and a shop sign) keep a uniform metalness: no reference says where that shader keeps it.

**A uniform metalness needs B = 1** (2026-11-03). glTF's metalness is `metallicFactor` × the texture's B, and every
Unreal material OFAST uses multiplies the same way (Interchange's glTF masters, the tint-mask, overlay and decal
masters). A material with a roughness texture but no metalness texture gets its `g_flMetalness` as the factor, but
OFAST wrote B = 0 into that texture (`*_rough.png`) from the first whole-map export on, so the product was 0: 281
metals on de_nuke, de_dust2, de_mirage and de_inferno (de_nuke's corrugated ceilings `hr_metal_corrugated_002`, its
stair gratings and trims) rendered as white or light grey paint. B is now 255 there, so the factor sets the
metalness.

Decoded CS2 normals follow glTF's convention, +Y up in the texture (checked on three de_inferno textures: the normal's
Y correlates with the height map's slope down the image rows, r ≈ +0.2 to +0.35, and X against the slope along
the columns, r ≈ −0.15 to −0.35). Unreal's convention is +Y down: Interchange sets `flip_green_channel` on the glTF
normal textures it imports, and `import_map.py` sets it on the ones it imports itself for the blend materials (it
did not before 2026-10-16, so their bumps were lit upside down).

## Characters and weapons (`csgo_character`, `csgo_weapon`)

Where each of CS2's 807 character and weapon materials keeps its roughness (`examples/material_channels.rs`,
2026-10-22):

| Materials | Normal map | Roughness |
|---|---|---|
| 463 `csgo_character` | BC7 | normal map B |
| 94 `csgo_character` (the SAS body, …) | BC5 (RG only), plus `g_tAnisoGloss` | `g_tAnisoGloss` R and G (anisotropic) |
| 250 `csgo_weapon` | BC5 | `g_tMetalness` R |

The texture compiler notes in each texture's editor info say the same (`Mip HemiOctIsoRoughness_RG_B` for normal
maps holding roughness, `Mip AnisoRoughness_RG` for `g_tAnisoGloss`). Until 2026-10-22 OFAST read B of every
`csgo_*` normal map, which is 0 on BC5: the 94 anisotropic bodies were mirror-smooth, the "too glossy" agents of
M4.1. Weapons were right (R of `g_tMetalness`).

**Weapons' and agents' specular.** `csgo_weapon` reflects 2 % at normal incidence off non-metals, not the 4 % glTF
assumes (ValveResourceFormat's complex shader, `F0 = 0.02`): the export adds `KHR_materials_specular` with
`specularFactor` 0.5. Interchange creates the glTF master's `SpecularFactor` parameter at 1 whatever the file says,
and without a specular texture the master's Specular is `SpecularFactor` alone, so F0 = 0.08 × `SpecularFactor`
([lighting.md](lighting.md#reflections-of-interchanges-gltf-master-2026-10-18)). `import_demo.py` sets it by the rule
`import_map.py` uses for maps (`tools/unreal/gltf_specular.py`: specularFactor × the IOR term, 0.5 at glTF's IOR
1.5): 0.25 on weapons (F0 0.02), 0.5 on other materials (F0 0.04), finding each instance through its mesh's material
slot, since Interchange shortens long instance names in the middle (`weapon_kni_e_karambit`). CS2's character
materials (`csgo_character`: agents, gloves, arms) keep 1, F0 0.08 (`CHARACTER_SPECULAR_FACTOR`): CS2 gives its
agents a rim light that OFAST does not convert (and, until 2026-10-26, a cloth sheen OFAST did not either), and
without them the agents read darker than CS2's; F0 0.04 darkened them further. Aurora vs FURIA round 5, CS2's
Chase Cam views against Unreal's from the same camera (default picture), before the cloth shading: an SAS agent in
the shade read 0.60 of CS2 at 0.08 and 0.48 at 0.04, the ground beside him 0.97; KSCERATO in the sun 0.96 and 0.92,
the ground 1.09. A stand-in. Their cloth-shaded materials (`F_CLOTH_SHADING`) carry a specular texture instead
(below).

**Cloth shading** (2026-10-26). CS2's character shader (as Source 2 Viewer's `complex.frag`, `texturing.slang` and
`pbr.slang` rebuild it) shades cloth where `g_tMetalness` B × (1 − G) is set, G being metalness as on the other
materials: there F0 = `g_flSheenTintColor` × √albedo × `g_flSheenScale` (saturated) with a Charlie lobe (α =
roughness²) in place of the GGX highlight, the cloth keeping all its diffuse light; elsewhere F0 0.04. glTF's
`KHR_materials_sheen` is that lobe family. A `csgo_character` material with `F_CLOTH_SHADING` whose `g_tMetalness`
holds a cloth mask (a mean of at least 0.05: the Phoenix balaclava, body and legs, the SAS uniform and sleeves, about
0.5; not the gloves and the SAS lenses, which set the flag too but whose compiled constants have none) gets a sheen
texture (RGB √(linear albedo) × `g_flSheenTintColor` (sRGB → linear) × `g_flSheenScale` (default 0.667) × the mask
as the sheen colour, A the mask itself as the sheen roughness) and a specular texture (A 1 − the mask,
`KHR_materials_specular`). Interchange draws it with its sheen master (`/InterchangeAssets/gltf/M_Sheen`, Unreal's
Cloth shading model), which takes the sheen colour as the Fuzz Color and wires the sheen roughness to the Cloth input:
the lerp from the ordinary highlight to the cloth lobe (`ClothBxDF`), the blend CS2 makes by its cloth mask, hence
the mask there rather than a roughness (the cloth lobe takes the main roughness, as CS2's does; another glTF reader
gets the broadest sheen on the cloth). Off the cloth the specular texture gives F0 0.04 (`import_demo.py` leaves the
`SpecularFactor` of these at 1). Before, the balaclava's knit took a glossy highlight at roughness 0.44 and F0 0.08
and read as leather or metal where CS2 shows matte olive knit. A first pass used the colour texture as the sheen over
the whole material with no specular: matte, but darker; the roughness in the sheen texture's A (Cloth then the
roughness) gave 0.69, 0.62 and 1.23 on the boxes below. Against CS2 from its camera positions (round 5, Aurora vs
FURIA), the mean brightness of a lower-body box: YEKINDAR's trousers at 34118 0.74 of CS2's (0.57 with the first
pass), XANTARES's SAS legs at 34416 0.64 (0.57), YEKINDAR's trousers at 37975 1.32 (0.95), where Unreal's light on
him is stronger than CS2's. The SAS blue reads a little greyer than CS2's navy.

Until 2026-10-23 `import_demo.py` wrote the glTF's 0.5 itself, matched by instance name: weapons drew F0 0.04, and
in agent files whose instance names Interchange shortened some weapons (a karambit) kept 0.08. Per-pixel F0
((`ShowFlag.Lighting 0` − the same with `ShowFlag.Specular 0`) / 0.45, through a straight tone line; the round's 13
dropped-weapon models and 4 agent models against the sky; pixels where `SpecularFactor` 0 leaves no metal
reflection): weapons median 0.0385 before, 0.0192 after (94 % within 0.01 – 0.03; most of the rest are the molotov's
flame and liquid and the C4's panel, other shaders, at 0.04); agents 0.077 (0.0385 with the glTF rule). Medians sit a
little under 0.02 / 0.04 / 0.08 where occlusion dims Specular. Lit, the weapons barely change: a FAMAS in the shade
(close-up at tick 34230) reads 5 – 7 % darker on its plastic, the map not at all. Against CS2 the difference cannot
be judged: every weapon in the round's CS2 views close enough to see wears a paint kit (OFAST draws the default
finish until M10), and the light around them differs more than 2 % of reflectance does
(`test-data/shots/weapon_specular/compare_weapons_cs2.jpg`).

**Not converted** (glTF has no equivalent OFAST uses yet): characters' rim light (`g_flRimlightStrength`,
`g_flRimlightPower` on two of the round's 14 agent materials, the SAS lenses and the Phoenix legs; no public reference
has its formula, Source 2 Viewer only notes `g_tMetalness` A as its mask), retro-reflectivity
(`g_tMetalness` R with `F_RETRO_REFLECTIVE`), the characters' colour and roughness adjustments, anisotropy itself, and
`g_flMetalnessTransitionBias` on weapons, which no public reference explains. Metal parts take their colour as F0 as
in the standard model; knife blades, whose colour texture is dark grey (sRGB ≈ 0.38), render darker than in CS2.

Checked on round 5 of the match demo against CS2 through players' eyes (`test-data/shots/replay_r5e/
agents_26508_cs2_old_new.png`, `compare_materials_r5.png`): the SAS jackets and sleeves lost their silvery mirror
sheen and read as dark navy cloth like CS2's; CS2's blue is a little more saturated (its cloth sheen).

## Two-layer blend materials (`csgo_lightmappedgeneric`, `F_LAYERS`)

Ground and painted walls mix two texture sets (`g_tColor` / `g_tLayer2Color`, …) with a per-vertex weight
(vertex attribute `TEXCOORD 4`, `R8G8B8A8_UNORM`; all four channels hold the same value) shaped by
`g_tBlendModulation`:

```
blend = smoothstep(max(0, mask − softness), min(1, mask + softness), weight)
F_FANCY_BLENDING 1: mask = modulation.G, softness = modulation.R
F_FANCY_BLENDING 2: mask = modulation.G, softness = g_flBlendSoftness
F_FANCY_BLENDING 3: mask = modulation.A, softness = g_flBlendSoftness
F_FANCY_BLENDING 0: blend = weight
```

glTF has no layered materials: OFAST writes the weight as `COLOR_0` and both layers' PNGs in
`extras.ofast.layers`. `import_map.py` builds `M_OFAST_LayerBlend_v2` (by script, from material nodes) and gives
each blend material an instance of it. Unreal hands `COLOR_0` to materials as the linear value written (checked
with `tools/unreal/probe_vertex_color.py`: no sRGB encoding on the way).

Only `csgo_lightmappedgeneric` materials count as these blends (de_mirage 13, de_dust2 77, de_nuke 11).
`csgo_simple_3layer_parallax` (de_inferno's windows, 9 materials) has a `g_tLayer2Color` too, but its layers are a fake
room at depths behind the glass (`g_flLayer1Offset`, `g_flLayer2Offset`), not a painted blend; it shows its surface
layer only for now. Treating it as a blend crashed the Unreal import, which found no layer-2 normal map.

## Environment materials (`csgo_environment`, `csgo_environment_blend`)

The newer maps' shaders: 334 + 369 of de_inferno's 922 materials (walls, streets, props). Sources: Valve's compiled
shaders as decompiled by Source 2 Viewer (tracked in SteamTracking's GameTracking-CS2) for parameter names, defaults,
channels and the default pixel-shader path; Source 2 Viewer's reconstruction of the colour-matrix functions, which
Valve's files only name. Code: `crates/ofast-core/src/export/environment.rs`.

| Texture (layer N) | R | G | B | A |
|---|---|---|---|---|
| `g_tColorN` (sRGB) | colour | colour | colour | occlusion (translucency with `F_ALPHA_TEST`) |
| `g_tHeightN` | height | tint mask | occlusion with `F_ALPHA_TEST` | metalness (if `g_bMetalnessN`, default on) |
| `g_tNormalN` | hemi-octahedral normal | hemi-octahedral normal | roughness | — |

Per layer, the shader adjusts the colour (`c` linear, `avg` = the colour texture's stored average, its
"reflectivity"; parameters missing from the material take the shader's defaults):

```
mask      = saturate(((height.G − 0.5) · g_fTintMaskContrastN + 0.5) · g_fTintMaskBrightnessN)
corrected = colour correction: contrast around avg, brightness, then saturation around the grey Σ cᵢlᵢ² / Σ lⱼ²
            (l = Rec. 709 weights)                    g_fTextureColorContrastN / BrightnessN / SaturationN
adjusted  = corrected pulled towards g_vTextureColorTintN by its saturation s (chroma × s, luminance × s²)
colour    = lerp(mode 1 ? corrected : c, adjusted, mask)          g_nColorCorrectionModeN: 0 "Mask All", 1 "Mask only Tint"
colour    = model tint (rendercolor): towards the tint's hue at the same luminance, by mask × (1 − darkest channel)
roughness = saturate(((normal.B − 0.5) · g_fTextureRoughnessContrastN + 0.5) · g_fTextureRoughnessBrightnessN)
occlusion = saturate(lerp(x, z, a^y)), g_vAmbientOcclusionLevelsN → (−x, −log2(1 − y), 2 − z)
```

"Mask All" means the tint mask limits every adjustment, not only the tint. Unset occlusion levels are (0, 0.5, 0), so
occlusion = saturate(2a); most materials set (0, 0.5, 1), i.e. occlusion = a.

glTF has no place for these, so the exporter bakes each layer: `<colour>_cc_<hash>.png` (colour after its
adjustments, without the model tint — see "Model tint" below) and `<normal>_surface_<hash>.png` (glTF
metallic-roughness: R occlusion, G roughness, B metalness; also the occlusion texture). Layer 1 is the glTF material.

### Which bakes are written

A bake is keyed by what changes its pixels, nothing else (`ColorJob::new`, `SurfaceJob::new` in `environment.rs`):

| Setting | Counts for the colour bake when | Counts for the surface bake |
|---|---|---|
| contrast / saturation / brightness | not all 1 | never |
| `g_vTextureColorTintN` | it has a saturation (white and greys change nothing) | never |
| `g_nColorCorrectionModeN` | there is a colour correction | never |
| tint mask (`g_tHeightN`.G, its contrast and brightness) | something reads the mask (a tint, a baked model tint, or a correction in "Mask All") | never |
| model tint (`rendercolor`, scene-object tint) | only with `--bake-model-tints`: not white, and the layer takes one (`g_bModelTintN` × `g_flModelTintAmount` ≠ 0) | never |
| roughness, metalness, occlusion levels | never | always |
| `g_tColorN` alpha / `g_tHeightN` | — | colour alpha unless alpha-tested; height when it holds metalness or (alpha-tested) occlusion |

A colour that nothing changes is not baked: the material uses the plain colour texture (exact, where a bake would
round dark values through the linear table). The height texture (as stored, `<height>_raw.png`) is written where
Unreal reads it: for `csgo_environment_blend` (the height blend) and for a layer whose model tint Unreal applies (the
tint mask). Then the glTF writer stores identical pixels once, whatever made them, and names a bake after the first
8 hex digits of its pixel hash, so a file name always means the same pixels (`import_map.py` imports each texture
name once and would otherwise keep a stale bake after a re-export).

Why it matters: de_inferno's placements give one plaster texture over 100 tints. Baking every (texture, settings,
tint) wrote 1049 colour bakes (8.9 GB, at 2048² mostly). Keyed by what changes the pixels, with the tints still
baked: 555 (3.3 GB), export 5.4 GB. With the tints left to Unreal: 126 bakes (0.76 GB) — the environment layers use
269 colour textures, bakes and plain ones — plus 39 height textures for tinted single-layer materials (10 MB); the
`textures` folder holds 1099 files, 2.6 GB, instead of 1467 files, 5.1 GB, and the export 3.3 GB.

### Model tint

The model tint (`rendercolor`, a placement's tint colour) recolours a layer's tint-masked area: towards the tint's
hue at the same luminance, capped at 3 × luminance × the tint's brightest channel, by strength × mask × (1 − the
tint's darkest channel), strength = `g_flModelTintAmount` × `g_bModelTintN` (both default 1). A white tint changes
nothing, and a layer with the strength at 0 ignores tints.

Every placement tint gets its own glTF material (`<name>_tintRRGGBB`), and by default all of them share the
untinted colour texture. The tint travels in `extras.ofast.environment`, written for every environment material:

```
"environment": {
  "model_tint": [r, g, b],            linear RGB (white = none)
  "model_tint_baked": false,          true with --bake-model-tints: already in the colour, do not apply again
  "layer1": { "color", "normal", "surface", "height": "textures/….png" or null,
              "tint_strength": g_flModelTintAmount × g_bModelTint1, "tint_mask": [contrast, brightness] },
  "layer2": { … }                     csgo_environment_blend only
}
```

`import_map.py` applies it with the material function `MF_OFAST_ModelTint_v1` (the formula in HLSL; the reference
is `model_tint` in `environment.rs`), the mask being the height texture's G after the layer's contrast and
brightness, as in the bake. Its users:

- `M_OFAST_HeightBlend_v2` (every `csgo_environment_blend`): each layer's colour is tinted, then the two are blended.
- `M_OFAST_Environment_v1` (every single-layer `csgo_environment`, tinted or not): colour, normal, surface and height
  of layer 1; an instance overrides the blend mode for alpha-tested (masked at the glTF `alphaCutoff`) and
  translucent materials, and two-sidedness. Not Interchange's glTF material, which has no model tint. (That is how
  stale Interchange materials were found: de_inferno's project still showed the conversion from before the
  environment bakes, its terrace tablecloths solid dark red instead of red and white check. `import_map.py` now
  rebuilds the Interchange materials an older export left, see
  [decision 006](../decisions/006-reimport-rebuilds-stale-interchange-assets.md).)
- `M_OFAST_Skybox_v4` (3D-skybox geometry): layer 1's tint, like the rest of its glTF stand-in.

Checked on de_inferno against the same export with `--bake-model-tints`, both through these masters: base-colour
renders (no lighting) of the three views differ by 0.3–0.6 sRGB levels on average.

Other glTF readers (Blender, viewers) see the untinted colour. `ofast export-map --bake-model-tints` bakes each
tint into its own colour texture instead (the earlier behaviour: de_inferno 555 colour bakes), and sets
`model_tint_baked` so that Unreal does not tint twice.

`csgo_environment_blend` mixes its two layers by height. The weights are painted per vertex in `TEXCOORD 4`
(`VertexPaintBlendParams`): x = layer 2, w = extra softness; OFAST writes them as `COLOR_0`. Layer 2's weight
(without the shader's view-distance softening):

```
paint = saturate(1.1 x − 0.05)        soft = clamp(w + g_flBlendSoftness2, 0.0001, 1)
Sᵢ = g_flHeightMapScaleᵢ + soft       zᵢ = g_flHeightMapZeroPointᵢ (default 0.5)
H1 = (h1 − z1) S1
H2 = (h2 − z2)(S2 − 2 soft) + lerp(−z1 S1 − (1 − z2) S2 − soft, (1 − z1) S1 + z2 S2, paint)
wᵢ = max(Hᵢ − max(H1, H2) + soft, 0)
weight = saturate(w2 / (w1 + w2 + 0.0001) · lerp(0.5, h2, g_flMaskWithHeight2) · 2)
```

Paint 0 always gives layer 1 and paint 1 layer 2; in between, the higher surface (stones above mortar) wins. The
exporter lists both layers' files (colour, normal, surface, height) in `extras.ofast.environment` (above) and the
blend settings (`softness`, `zero_point`, `scale`, `mask_with_height`) in `extras.ofast.height_blend`;
`import_map.py` builds `M_OFAST_HeightBlend_v2` with the formula in a Custom (HLSL) node and gives each blend
material an instance of it.

Not reproduced yet: `F_BLEND_EFFECTS_2` (a border tint and bevel along the blend line, 333 of the 369), the shared
colour overlay (`F_SHARED_COLOR_OVERLAY`, 167: a grime texture on a second UV set), normal contrast
(`g_fTextureNormalContrastN`), per-vertex tint (`COLOR0`), UVs scaled by the model's scale
(`g_nScaleTexCoordUByModelScaleAxis`), and the parallax windows.

## Model tint of prop shaders and their tint masks

`csgo_complex`, `csgo_vertexlitgeneric`, `csgo_foliage` and `csgo_simple_3layer_parallax` (props, plants, doors,
crates) **multiply** the colour by the placement's tint. Unlike the environment shaders they do not keep luminance:
white becomes the tint, green under a red tint becomes nearly black. Code: `crates/ofast-core/src/export/tint.rs`.

The tint each placement gets (the shaders' vertex code, decompiled in GameTracking-CS2; colours sRGB → linear):

```
tint   = lerp(1, rendercolor, g_flModelTintAmount) × g_vColorTint      defaults 1 and white
         csgo_simple_3layer_parallax has no g_flModelTintAmount (as if 1)
         csgo_vertexlitgeneric with F_NOTINT ("Prevent Tinting"): no tint at all
colour = albedo × tint                                   without F_TINT_MASK
colour = albedo × lerp(1, tint, g_tTintMask.R)           with F_TINT_MASK
```

`g_flModelTintAmount` 0 means the material ignores placement tints (120 `csgo_complex` materials on the six maps
exported so far, mostly de_nuke's); `g_vColorTint` tints a material whatever its placement (54 `csgo_complex`
ones, mostly light greys). `g_tTintMask` is a single-channel texture (BC4), read in R, white by default; with
`g_bUseSecondaryUvForTintMask` it uses the second UV set (20 materials). It has no contrast or brightness of its
own. The masked formula is the one part not read from Valve's files: they decompile only each shader's default
variant, which has no tint mask. It is Source 2 Viewer's reconstruction, and `csgo_vertexlitgeneric`'s default
variant has the same form (`lerp(albedo, albedo × tint, saturate(colour.a + g_flInverseBlendTint))`, with
`g_flInverseBlendTint` 1 without a mask, 0 with one, −1 with `F_NOTINT`). Checked in CS2 on de_inferno's T-spawn
tree ([decision 007](../decisions/007-tint-masks-of-prop-shaders.md)).

Where masks are used (`cargo run --release --example shader_census`, the 24 official maps): `csgo_complex` 426
materials, `csgo_vertexlitgeneric` 132, `csgo_foliage` 40, `csgo_simple_3layer_parallax` 24, and
`csgo_static_overlay` 5 (not handled: its "Material Reference" mode takes an environment-style mask, unchecked).
Each placement tint makes one more glTF material: de_dust2 has 264 tinted `csgo_vertexlitgeneric` ones (doors, window
frames, crates), de_nuke 198 `csgo_complex` ones, de_inferno 80 (its potted plants and bushes, hanging clothes,
parasols, luggage), de_anubis 76, de_vertigo 28, de_mirage 1.

How OFAST writes them:

- **Without a tint mask** (or a mask without a colour texture): the tint is the glTF `baseColorFactor`, exact.
- **With a tint mask** under a tint that is not white: the colour texture stays untinted (shared by every tint, the
  factor white) and the tint goes into `extras.ofast.tint_mask`:

  ```
  "tint_mask": {
    "tint": [r, g, b],     linear, the formula above
    "texture": "textures/<mask>_raw.png" (the mask in R), null when baked
    "uv": 0 | 1,           the mask's UV set
    "baked": false         true: already in baseColorTexture, do not apply again
  }
  ```

  `import_map.py` gives these materials an instance of `M_OFAST_TintMask_v1`: glTF's metallic-roughness inputs as
  Interchange's glTF material uses them (colour × `BaseColorFactor`, normal, roughness and metalness × their
  factors, occlusion, alpha mode and sidedness as instance overrides) with the colour × lerp(1, `ModelTint`,
  `TintMaskTexture`.R), the mask sampled with UV set 0 or 1 (`TintMaskUV`; set 1 is not checked in a render yet: no
  tinted placement on the maps exported so far uses it). Untinted placements keep Interchange's glTF material.
  Checked on de_inferno against CS2: the T-spawn tree and the CT spawn's flower boxes have green leaves and red
  flowers, as in CS2, instead of being red all over (decision 007). On de_dust2 the T spawn's kerb is red and white
  as in CS2 (its white segments are `F_NOTINT` and were tinted pink), and on de_nuke the T spawn's blue door has
  CS2's hue. Six views aimed at tinted doors, window bars, bins, a taxi and crates on the two maps
  (`tools/compare/views/`) match CS2 by eye and within a few sRGB levels where measured. Tinted props on de_nuke stay a little less saturated than CS2, masked or not, like its untinted shaded
  walls: lighting or CS2's colour LUT, not the tint (decision 007).
- **`ofast export-map --bake-model-tints`**: the masked tint is baked into a colour texture of its own
  (`<texture>_tint_<hash>.png`, `"baked": true`), for other glTF readers. Masks on the second UV set have another
  layout than the colour and are never baked: Unreal applies those either way.

Why not bake by default: de_dust2 has 261 (colour, tint) pairs over 44 prop textures (670 MB of PNGs), de_nuke 190
over 61 (251 MB); the masks the material reads instead are small (BC4, 512² for de_inferno's plants).

Not reproduced: `csgo_foliage`'s colour correction (`g_vTextureColorCorrectionTint`, contrast / saturation /
brightness, masked or not by `g_nColorCorrectionMode`; neutral on every map exported so far), its height gradient
(vertex colour R brightens the colour by up to `g_flHeightGradientAmount`: de_inferno's downey willow bushes have 1)
and vertex-colour occlusion; the tint of shaders not checked (`csgo_lightmappedgeneric`, `csgo_static_overlay`,
`csgo_simple`, …) stays a plain multiply by the placement tint over the whole surface, ignoring their
`g_flModelTintAmount`, `g_vColorTint` and masks.

The 3D skybox's master (`M_OFAST_Skybox_v4`, see `setup_skybox` in `import_map.py`) applies the same masked tint:
colour × lerp(1, `MaskedTint`, `TintMaskTexture`.R), the mask on UV set `TintMaskUV`. `MaskedTint` is a parameter of
its own, apart from the environment shaders' `ModelTint`, and stays white for materials without a mask. Three masked
materials sit in skyboxes: de_anubis `venice_boat_2_tintc7c5c5`, de_dust2 `dust_windows_01_tint000000` and de_nuke
`curbs_001_tint000000`. They are small or far away (boats off de_anubis's coast, an antenna card, a strip of
floor), so they were checked by reading the three imported instances back (parent v4, `MaskedTint` = the tint,
`TintMaskTexture` = the mask), not in a render. The de_dust2 and de_nuke tints (000000) are skybox scene objects
stored with `m_vTintColor` (0, 0, 0, 0), which means untinted: commit 5272b68 (branch `claude/brave-cray-9119b1`)
reads them as white, after which they have no tint mask to apply and de_anubis's boat is the only masked skybox tint.

## Draw-call tint

A model's draw call can carry a colour of its own, next to its material: `m_vTintColor` (three floats) and
`m_flAlpha` in the mesh's `MDAT` ([model.md](model.md#mdat-mesh--draw-calls)). Hammer stores there the colour picked
for a mesh face or an overlay (materials whose searchable user data has `VertexPaintUIPickColor`), so the material
can stay white and be reused in any colour. de_nuke's road paint is the case that showed it: the parking bays,
"no parking" lines and "NO-IDLE ZONE" text are `hr_nuke_parkingstripe_single`, `hr_nuke_noparking_tiled` and
friends, `csgo_lightmappedgeneric` overlays whose colour texture is translucency only (RGB white,
`TextureLayer1Color` white), placed by scene objects with a white `m_vTintColor`, yet CS2 draws them yellow. The
yellow is the draw call's (0.851, 0.459, 0.046) in the overlay model (`n0_lr0_c202_s_mesh_overlay202.vmdl`).

- **The floats are linear.** Through gamma 2.2 every value found gives whole sRGB bytes (the road paint 237.0,
  179.0, 63.0; the floor arrows 118.0), through the sRGB curve they do not (237.5, 180.5, 60.7): Hammer's colour
  picker bytes, raised to 2.2.
- **How CS2 applies it.** Its shaders get one 8-bit sRGB tint per instance and decode it in the vertex shader
  (`csgo_complex`, `csgo_static_overlay`: `lerp(1, tint, g_flModelTintAmount) × g_vColorTint`, opacity × the tint's
  alpha). The draw call's colour reaches them that way, like a placement tint.
- **How OFAST applies it.** The draw call's tint is encoded back to sRGB (gamma 2.2) and multiplies the placement's
  tint (a scene object's `m_vTintColor`, an aggregate fragment's, an entity's `rendercolor`), its alpha the
  placement's alpha (`DrawCall::placement_tint` in `crates/ofast-core/src/model/mod.rs`). The product then goes
  through the material's tint rules like any placement tint (the sections above): a `baseColorFactor` for most,
  `extras.ofast.tint_mask` for masked prop shaders, `extras.ofast.environment.model_tint` for environment shaders
  (which ignore the alpha; no tinted draw call of theirs has one below 1). Materials with `g_flModelTintAmount` 0 or
  `F_NOTINT` ignore it, as in CS2 (de_nuke's `airduct_hvac_001` and `hr_metal_railing_001_card`, painted grey,
  stay as their texture), and a masked one tints its mask only (`hazard_stripe_001_metal_railing`, painted the road
  paint's yellow). A variant with less than full alpha is named `<name>_tintRRGGBBAA`.
- **Which order the engine multiplies them in is not known**: on the nine maps counted below, every tinted draw call
  is placed with a white tint, and no aggregate fragment draws a tinted draw call (the fragments' own `m_vTintColor`
  carries Hammer's colour there).

Tinted draw calls in the main world (`cargo run --release --example drawcall_tints -- <map>`, which lists each
material with its tint, alpha and shader; the 3D skybox adds its own, e.g. de_nuke's tinted far buildings):

| Map | Overlays | Other scene objects |
|---|---|---|
| de_train | 578 of 707 | 72 of 378 |
| de_overpass | 148 of 384 | 22 of 214 |
| de_nuke | 145 of 237 | 31 of 149 |
| de_anubis | 75 of 135 | 55 of 127 |
| de_vertigo | 44 of 92 | 8 of 52 |
| de_inferno | 32 of 263 | 23 of 203 |
| de_dust2 | 14 of 56 | 37 of 88 |
| de_ancient | 9 of 25 | 2 of 92 |
| de_mirage | 8 of 301 | 3 of 56 |

Checked on de_nuke against CS2 ([decision 008](../decisions/008-draw-call-tints.md)): the parking bays and
"no parking" lines are yellow at both spawns (hue 36–38°, CS2 43–44° in the sun; white before). In direct sun the
paint stayed paler, as the white lines did before: Unreal lit the translucent overlay apart from the asphalt under
it, now fixed with mesh decals ("Translucent overlays: mesh decals" below).

Many are opacity only: de_nuke's 35 scuff decals (`scuffs_overlay_001`, alpha 0.12–0.73) were drawn at full
strength before. Others are colours: de_nuke's grey floor arrows (118), red stripes and "X" marks, its silo and pipe
trims. Most shaders are involved (`csgo_static_overlay`, `csgo_lightmappedgeneric`, `csgo_complex`, `csgo_glass`,
a few `csgo_environment(_blend)` on de_train and de_overpass; `csgo_effects` is not exported).

## Translucent overlays: mesh decals

An overlay is a surface lying on another one: road paint, signs, stains. CS2 lights it like the surface under it
(same lightmap texel, same sun shadow), so blending α·lit(paint) + (1 − α)·lit(ground) is the same as lighting
α·paint + (1 − α)·ground once. A translucent Unreal material is lit on its own instead: Interchange's glTF material
for `BLEND` (`MI_Default_Blend`, parent `/InterchangeAssets/gltf/M_Default`) uses the translucency lighting mode
Surface TranslucencyVolume, i.e. direct light from the translucency lighting volume and indirect light from Lumen's
translucency volume, both coarse grids around the camera. de_nuke's yellow paint got less sun than the asphalt it
lies on and turned orange-brown; the white lines before it were grey (175 on 167).

So `import_map.py` turns the overlays blended with plain alpha into **mesh decals**: `csgo_lightmappedgeneric` with
`F_OVERLAY` + `F_TRANSLUCENT`, lit `csgo_static_overlay` with `F_BLEND_MODE` 1, and translucent `csgo_complex` with
`F_DEPTH_BIAS` (`is_decal_overlay`). The last are models lying on a wall or floor, placed by Hammer's mesh overlays:
de_inferno's trim decals (plaster patches, leaks and cracks over the house fronts, 67 placements), de_nuke's drain
covers and the SWAT van's lettering, de_vertigo's `sign_number_0` ([decision
010](../decisions/010-translucent-decals-and-per-pixel-lighting.md)). Each gets an instance of
`M_OFAST_OverlayDecal_v2` (Deferred Decal domain, translucent): colour texture × `baseColorFactor` (the draw-call or
placement tint) × lerp(1, `ModelTint`, `TintMaskTexture`.R) (a tint mask, as for the prop shaders above:
`inferno_trim_decal_01`'s; white otherwise), opacity = colour alpha × the factor's alpha (a draw call's alpha),
normal, roughness and metalness with their factors. Unreal draws a decal material on a static mesh as a mesh decal:
it blends colour, normal and roughness into the GBuffer before lighting (DBuffer decals), which is CS2's arrangement.
The instances go on the world's placements as component overrides; the 3D skybox's copies keep the translucent
material. The glTF is not changed.

| de_nuke, paint / asphalt luminance | CT spawn, sun: bays / line | T spawn, shade: bays |
|---|---|---|
| CS2, reference shots | 2.35 / 2.07 | 2.29 (hue 62°) |
| CS2, fresh F12 captures (auto exposure) | 2.13 / – | 2.01 (hue 60°) |
| translucent (before) | 0.97 / 0.95 | 1.62 (hue 38°) |
| mesh decal | 2.07 / 1.86 | 1.86 (hue 57°) |

Measured with `tools/compare/overlay_contrast.py` on the most saturated 5 % of yellow pixels against the asphalt
beside them (luminance of the displayed colours: lit ratios compare only at the same exposure, since the tone curve
compresses a near-white paint). Details and the per-pixel translucent alternative in
[decision 009](../decisions/009-overlays-as-mesh-decals.md). In the base-colour views (CS2 `mat_fullbright 1`,
Unreal `ShowFlag.Lighting 0`) Unreal's paint is a plain alpha blend at the texture's opacity (0.46–0.49, texture
0.486), while CS2's is about 1.27× more opaque (0.57–0.61) and a little yellower, for a reason not found
(not compensated).

`csgo_static_overlay`'s other blend modes are handled apart ("Static overlay blend modes and Mod2x" below).

## Other translucent surfaces: lit per pixel

Translucent surfaces that do not lie on another one (glass, chain-link fence and palm cards, signs such as
de_dust2's container sign) stay translucent, lit with the translucency lighting mode **Surface ForwardShading**
(direct light per pixel with its shadows; [lighting.md](lighting.md#translucent-surfaces-and-overlays)). Interchange's
glTF master uses Surface TranslucencyVolume, which an instance cannot change, and the plugin's content is not edited,
so `import_map.py` keeps copies in `/Game/OFAST/Materials`: `M_OFAST_glTFDefault_v1` (Interchange's `M_Default` with
the per-pixel mode) and `MI_OFAST_glTFDefault_Blend_v1` / `MI_OFAST_glTFDefault_Blend_DS_v1` (its one- and two-sided
translucent instances, parented to the copy). After the scene import, `light_translucent_per_pixel` re-parents the
Interchange instance of every `BLEND` material `lit_per_pixel` names from `MI_Default_Blend(_DS)` to the copy; the
parameters are the same, so the instance keeps its textures and factors. Left out: the decal overlays above, the
static overlays in their other blend modes (Mod2x, alpha test …; "Static overlay blend modes and Mod2x" below) and the
unlit cards ("Unlit materials" below). OFAST's environment and tint-mask
masters, whose instances can be translucent through `set_alpha_overrides`, have the per-pixel mode too. All three
draw their translucency before the depth of field (`TRANSLUCENCY_PASS`, since 2026-11-03): Unreal composites the
smokes (Heterogeneous Volumes) over the scene after that pass and before the after-depth-of-field one, the default,
which it lays over everything at the end, so window glass showed through a smoke in front of it (de_anubis, round 14,
smoke 454: the user's "the smoke is see-through"). A pane in front of a smoke is dimmed by the smoke behind it
instead, which nearly clear glass hardly shows; Unreal's "Composite with Translucency" project setting, which sorts
them by depth, still showed the windows 300 units away and tinted the realistic picture blue. Measured in
[decision 010](../decisions/010-translucent-decals-and-per-pixel-lighting.md): in the sun the SWAT lettering and the
container sign were at 0.81 and 0.70 of their per-pixel luminance before; against CS2 their contrast with the
surface around them went from 0.70 and 0.68 of CS2's to 0.87 and 0.91.

## Glass (`csgo_glass`)

CS2's windows, lamp glass and plastic wrap (15 materials on de_nuke, de_mirage, de_inferno, de_anubis and de_vertigo)
have none of the usual parameters: no `g_tColor`, no `F_TRANSLUCENT`. Until 2026-11-03 OFAST exported them with no
colour texture and no blend mode, so every pane was opaque white (de_nuke's frosted observation window a white wall
where CS2 shows the reactor room through it). Their textures (`csgo_glass.slang` decompiled, SteamDatabase's
GameTracking-CS2; Source 2 Viewer's `csgo/csgo_glass.frag.slang`):

| Texture | Channels |
|---|---|
| `g_tGlassDust` | RGB the dust's colour (sRGB); A its coverage, remapped to opacity by `g_flTranslucencyRemap` (x at 0, y at 1). |
| `g_tGlassTintColor` | RGB the colour of the light let through (sRGB), times the model tint (`lerp(1, rendercolor, g_flModelTintAmount)`); A how much light from behind passes through the dust. |
| `g_tNormal` | hemi-octahedral normal in RG, roughness in B, as the other `csgo_*` shaders. |

CS2 adds the lit dust (and the light the dust scatters from what passes through: transmission × opacity × albedo ×
tint^1.6) to the scene behind, multiplied by one blend factor, the luma of the transmission (tint × (1 − opacity),
less what the front reflects): a coloured tint dims the scene without colouring it. The export bakes that into one
RGBA colour texture for glTF's `BLEND` (`gltf.rs`, `bake_glass`): A = 1 − luma(transmission) seen head-on, RGB the
dust's light divided by it. Clear glass comes out at A 0.04 (its Fresnel reflectance), a fully dusty pane as its
dust. Unreal lights it per pixel like the other translucent surfaces (above).

**What glass holds back of the light.** CS2's glass casts shadows unless the material has `F_DO_NOT_CAST_SHADOWS`,
and its light bake takes the dust's alpha as opacity (`LightSim_Opacity_A g_tGlassDust` in the decompiled shader): a
pane holds back the light its dust covers. Unreal's translucent surfaces hold back nothing, in shadows or in Lumen,
which does not see them. de_inferno's lanterns (`lamp_02_glass`, dust over three quarters of the pane) let all of
their lamps' light into Lumen once see-through: the church 2.02 → 2.81 of CS2's brightness (2.02 again with only the
glass reverted). The export writes each pane's mean dust opacity (`extras.ofast.glass_opacity`), and `import_map.py`
(`add_glass_occluders`) gives the meshes of a pane that casts shadows and holds back at least half of the light an
occluder: an invisible copy that casts shadows for every light and absorbs light in Lumen, as the shadow proxies do.
The church then reads 1.34. Only the lanterns are such panes on the maps checked (0.74); the shadow-casting windows
hold back 0.13 – 0.21 and let the light through. Tried first and dropped: *Cast Dynamic Shadow as Masked* on the
glass, also without Nanite (which draws no translucent material into its shadow maps): no view moved, since the
light reaches the room through Lumen.

`g_flTranslucencyRemap` defaults to (0, 1), Source 2 Viewer's default, although the decompiled shader declares
`Default(0)`: 8 of the 15 materials do not set it, de_nuke's frosted window among them, and CS2 draws that window's
dust (a half-white band across its lower part) where (0, 0) would leave the pane clear. Left out: the angles (CS2's
glancing views reflect more and tint deeper), the light from behind through the dust, and the fog over what is behind.
Measured on the four maps ([checks](../checks.md#glass-and-steel-2026-11-03)): de_nuke's observation room 1.67 → 0.93,
its decontamination room 1.41 → 0.97 (with the metals above), de_mirage's shop 0.77 → 0.99.

## Static overlay blend modes and Mod2x

`csgo_static_overlay` (Hammer's overlays) chooses its blend with `F_BLEND_MODE`, numbered as in the shader's feature
list (decompiled in GameTracking-CS2): `0="Opaque", 1="Translucent", 2="Alpha Test", 3="Mod2x", 4="Additive",
5="Multiply", 6="ModThenAdd"`. Only modes 0–2 can be lit (`F_LIT`). The exporter reads it (`OverlayBlend` in
`crates/ofast-core/src/export/gltf.rs`); other shaders keep their features (`csgo_unlitgeneric`'s own `F_BLEND_MODE`
stays `BLEND` in glTF: "Unlit materials" below).

| `F_BLEND_MODE` | How CS2 draws it | glTF | Unreal (`import_map.py`) |
|---|---|---|---|
| 0 Opaque | a lit surface, the colour's alpha unused | `OPAQUE`, colour without alpha | Interchange's opaque material |
| 1 Translucent | alpha blend | `BLEND` | lit: mesh decal (section above) |
| 2 Alpha Test | cut where the colour's alpha is below `g_flAlphaTestReference` | `MASK` at that reference | Interchange's masked material |
| 3 Mod2x | unlit multiply (below) | `BLEND` (glTF has no multiply blend; `extras.ofast.ints.F_BLEND_MODE` = 3) | `M_OFAST_OverlayMod2x_v1` (Modulate) |
| 4 Additive, 5 Multiply, 6 ModThenAdd | not on the six exported maps, not checked | `BLEND` | Interchange's translucent material |

Opaque and alpha-tested overlays need no decal: the exporter lifts every overlay 0.1 inch off its surface (it wins the
depth test), and opaque or masked surfaces are lit per pixel like the wall under them. de_nuke has 2 opaque (its red
"A" / "B" bombsite signs), 7 translucent, 1 alpha-tested and 30 Mod2x static overlay materials; de_inferno 13 / 6
alpha-tested / 1 Mod2x, de_anubis 7 alpha-tested / 4 Mod2x, de_vertigo 1 / 3, de_mirage and de_dust2 one Mod2x each.

**Mod2x.** The shader reads the colour texture without sRGB decoding in this mode (`SrgbRead(false)`, a texel of 128 is
0.502) and blends with `DstBlend One`; Source 2 Viewer's renderer writes `mix(0.5, colour, alpha)` for a
2 × source × destination blend, as Source 1's decal modulate did. The vertex shader decodes the placement / draw-call
tint to linear and multiplies the colour by it. So whatever is drawn under the overlay is multiplied by

```text
m = lerp(1, 2 × colour × tint, colour alpha × tint alpha)     colour: raw texture value, tint: linear
```

128 grey changes nothing, footprints and tyre marks darken (a texel of 40: × 0.31), scratches and caustics brighten up
to 2×. de_nuke's floor arrows are white under the draw-call tint 767676 (linear 0.18): × 0.36. Drawn as a plain alpha
blend, as before, these textures laid grey veils over the floors.

Unreal's **Modulate** blend does the same multiply on the HDR scene colour (`BF_DestColor` × the material's output,
not pre-exposed, faded to 1 by fog), so `M_OFAST_OverlayMod2x_v1` is an unlit Modulate surface rendered before depth of
field, whose emissive is `m` (`MOD2X_HLSL`) of the colour texture (imported as linear, i.e. raw) and
`BaseColorFactor`. Its instances go on the meshes like the other OFAST materials, so 3D-skybox copies get them too.
A decal cannot do it: with DBuffer decals on (the mesh decals above need them) Unreal turns a Modulate decal into a
translucent one (`FinalizeBlendDesc` in `DecalRenderingCommon.cpp`), and the DBuffer applies one 8-bit coverage value
to the base colour, `BaseColor × ColorOpacity + PreMulColor` (`ApplyDBufferData`): a grey darkening at most, no
brightening and no tinted multiply.

**Texture animation** (`F_TEXTURE_ANIMATION`: `g_vAnimationGrid`, `g_nNumAnimationCells`, `g_flAnimationTimePerFrame`,
`g_flAnimationTimeOffset`; de_nuke's caustics, 60 cells of an 8 × 8 atlas at 0.05 s) plays as a flipbook in the same
material (`MOD2X_FLIPBOOK_HLSL`), cells row by row from the top left; the random and scripted modes play sequentially
too. Not done for the other overlay materials (none animated on the six maps).

Checked on de_nuke against CS2 ([decision 011](../decisions/011-static-overlay-blend-modes.md), measured with
`tools/compare/mark_contrast.py`): floor arrows and marking squares darken the floor to 0.37–0.47 of its luminance
(CS2 0.35–0.47; 0.11–0.25 as a plain blend before), a marking's light band brightens it to 1.24 (CS2 1.24), and the
grey veils of the scuff quads are gone.

## Unlit materials (`csgo_unlitgeneric`, `csgo_black_unlit`)

Two CS2 shaders draw without any lighting. Valve's compiled shaders, as decompiled in GameTracking-CS2, read no
light, lightmap or probe in their pixel code:

- **`csgo_unlitgeneric`**: `colour = g_tColor × tint`, opacity = the texture's alpha × the tint's alpha, then fog
  (`g_bFogEnabled`). The tint is the prop shaders' one, built in the vertex shader: `lerp(1, rendercolor,
  g_flModelTintAmount) × g_vColorTint` ("Model tint of prop shaders" above; no tint mask). `F_BLEND_MODE`: 0 Opaque,
  1 Translucent, 2 Alpha Test, 3 Mod2x, 4 Additive, 5 Multiply, 6 ModThenAdd (the feature list; only the default
  variant's code is decompiled). `F_TWOTEXTURE` ("TwoTexture") adds a second colour texture `g_tColor2` with its own
  UV transform (`g_vTex2Coord*`); its use is not in the default variant. OFAST takes Source 1's `UnlitTwoTexture`
  rule, which the feature ports: the two textures multiply, colour and alpha.
- **`csgo_black_unlit`**: black, then fog. The material has no texture.

The exporter gives their glTF materials the extension **`KHR_materials_unlit`** (listed in `extensionsUsed`), keeps
`extras.ofast` as for any material, and gives `csgo_black_unlit` a black `baseColorFactor`. Without a factor, glTF
readers take white: Unreal drew those surfaces lit white. A two-texture card whose second texture has the default
transform gets the product baked into its colour texture (`<texture>_two_<hash>.png`: colours multiplied in linear,
alphas multiplied, at the larger texture's size); de_dust2's clouds' alpha goes from 0.043 on average to 0.010. Interchange imports an unlit glTF material as an instance of
its unlit master `/InterchangeAssets/gltf/M_Unlit` (`MI_Unlit_Opaque`, `_Mask`, `_Blend`, `_DS` when two-sided),
which takes only the base colour texture and factor. Before, they got the lit `M_Default` and were shaded by the sun.

CS2's unlit colour goes into the picture as it is, before exposure and tone mapping, like the sky. One unit of CS2
radiance is one unit of Unreal luminance with OFAST's light units (`sky_intensity` uses the same rule), so the
instances need no scale. In the realistic style (physical sun and auto exposure) they are too dark.

`import_map.py` leaves unlit materials out of the per-pixel lighting (`lit_per_pixel`). It gives the cards whose
`F_BLEND_MODE` glTF's alpha blend cannot say an Unreal blend mode on their Interchange instance (`set_unlit_blend_modes`):
4 Additive → Additive (Unreal adds colour × opacity). The other modes stay alpha-blended; no map exported so far
uses them. In the 3D skybox, translucent cards keep their Interchange instance. Opaque unlit materials there get the
lit skybox master (they need its depth offset); for `csgo_black_unlit` lit black is still black.

| Map | Unlit materials (placements) |
|---|---|
| de_mirage | `window_illum_backing` (3, opaque: the glow behind arched windows), `black_simple` (14); `wrongway_timer` (Translucent, the Retakes stopwatch bands) only sits on `func_brush`es that start disabled, which are not exported |
| de_dust2 | `nuke_clouds_002` (14, Additive, `F_TWOTEXTURE`, 3D skybox), `black_simple` (34) |
| de_inferno, de_nuke, de_anubis, de_vertigo | `black_simple` (10, 41, 21, 14) |

[Decision 012](../decisions/012-unlit-cards.md) has the checks against CS2.

## Self-illumination (`F_SELF_ILLUM`)

Lamp bulbs, fluorescent tubes, screens, lit signs and windows glow on their own. `csgo_weapon` (the StatTrak
display), `csgo_complex` and `csgo_vertexlitgeneric` share the parameters: their pixel shader (`S_SELF_ILLUM`,
decompiled on `csgo_weapon`) adds

    mask × 2^g_flSelfIllumBrightness × g_flSelfIllumScale × g_vSelfIllumTint × lerp(1, albedo, g_flSelfIllumAlbedoFactor)

to the light it computes, with the mask (`g_tSelfIllumMask`) and the tint read as sRGB colours. A material whose
mask is a plain value has a generated texture of it (`…_vmat_g_tselfillummask_….vtex`). The value is scene light, as
Unreal's emissive is ([lighting.md](lighting.md#one-unit-system-lux_per_unit)): it goes over unchanged.

The exporter writes it as glTF's `emissiveTexture` and `emissiveFactor` (tint × 2^brightness × scale), above 1
through `KHR_materials_emissive_strength`:

- albedo factor ½ or more on a map shader: the colour texture × the mask, texel by texel (`<colour>_glow_<hash>.png`,
  the two-texture product of "Unlit materials" above), so a lamp's housing stays dark and only its bulb glows;
- albedo factor ½ or more on a weapon: its colour texture (which may be painted) times the mask's average;
- below ½: the mask alone;
- a material that switches its glow off (scale 0, de_inferno's `…_glow_off` lamps) gets none.

Interchange imports the emissive into its glTF master; Lumen also bounces it a little onto what is around.

| Map | Self-illuminated materials |
|---|---|
| de_dust2 | `dust_hanging_light_02_on` (the lower tunnel's hanging lamps, 2^2.975) |
| de_mirage | `light_shop`, `lightbulb01a_on`, `wall_lamp_bulb` |
| de_nuke | 23: fluorescent tubes (2^3.8), bell lamps (2^5), recessed and office lights, control-room displays, the vending machine, lit windows (`window_001b`, 2^5) |
| de_inferno | 30 (`csgo_complex`): bulbs, lamp kits, the church's stained glass, a skybox mountain (albedo factor 0.9) |

Before (2026-11-02) only weapons had theirs: every map lamp looked switched off ([checks](../checks.md), item 6).

## Other rules

| Case | Handling |
|---|---|
| `csgo_unlitgeneric`, `csgo_black_unlit` | glTF `KHR_materials_unlit` (Interchange's unlit master); `csgo_black_unlit` black; `csgo_unlitgeneric` tinted like the prop shaders, its two textures (`F_TWOTEXTURE`) baked as their product, Additive (`F_BLEND_MODE` 4) blended additively in Unreal ("Unlit materials" above) |
| `F_TRANSLUCENT`, `F_BLEND_MODE` (other shaders) | glTF `BLEND`; in Unreal, overlays blended with plain alpha and `csgo_complex` decals (`F_DEPTH_BIAS`) are mesh decals ("Translucent overlays" above), the other translucent surfaces are lit per pixel ("Other translucent surfaces" above) |
| `csgo_static_overlay` | by its `F_BLEND_MODE`: `OPAQUE`, `BLEND`, `MASK`, Mod2x as `BLEND` with a Modulate material in Unreal ("Static overlay blend modes" above) |
| `F_ALPHA_TEST` | glTF `MASK`, cut at the material's `g_flAlphaTestReference` (0.5 when not set; 0.05–0.9 on the six maps) |
| overlays (decals, `OBJECT_TYPE_OVERLAY`) | pushed 0.1 inch along their normal so they win the depth test |
| `csgo_effects` (dust and light-shaft cards) | not exported (they appeared as white sheets; to be rebuilt as Unreal effects) |
| `sky_occluder` (`materials/tools/toolsskybox_occluder.vmat`) | not exported. Hammer's "occlude to skybox" surface: a tool material that ships in the game files (attributes `tools.toolsmaterial`, `mapbuilder.visblocker`, `mapbuilder.nonsolid`, `DoNotCastShadows`), whose colour texture is the editor's purple sign. CS2 never draws the sign: the surface is there to hide what is behind it, and the sky is seen in its place (views in CS2 from both sides, 2026-12-17). Of ten competitive maps' archives (de_ancient, de_anubis, de_cache, de_dust2, de_inferno, de_mirage, de_nuke, de_overpass, de_train, de_vertigo; 2026-12-17) only de_inferno's names it: CS2 1.42.0.2 (2026-12-16) put one above its roofs (one scene object, 4 triangles, 416 × 240 inches at y = 1472, z 576 – 816), which the export of 2026-11-21 did not have. Exported, it was a purple sign in the sky. Without it Unreal shows the geometry behind, as before that patch |
| tints (`m_vTintColor`, `rendercolor`, a draw call's own tint) | a scene object's tint of (0, 0, 0, 0) is none (older 3D skyboxes, [map.md](map.md#world-node-vwnod_c-data)); material named `<name>_tintRRGGBB` (`<name>_tintRRGGBBAA` when the alpha is not full); `baseColorFactor` (sRGB → linear) when the tint covers the whole surface; environment shaders tint only their tint mask, in Unreal's material ("Model tint" above), and so do prop shaders with `F_TINT_MASK` ("Model tint of prop shaders" above); the draw call's tint multiplies the placement's first ("Draw-call tint" above) |
| same file name in two folders | the second material is renamed `<name>_<folder>` (Unreal matches slots by name) |
| reflectance of non-metals | F0 0.04, CS2's for every non-metal but weapons (Source 2 Viewer's `complex.frag.slang`) and glTF's at its default IOR 1.5: OFAST's own masters leave Unreal's Specular at 0.5; Interchange's glTF master draws 0.08 for a material without a specular texture, so `import_map.py` and `import_demo.py` set `SpecularFactor` on its instances (`gltf_specular.py`: 0.5, 0.25 on weapons for their F0 0.02; [lighting.md](lighting.md#reflections-of-interchanges-gltf-master-2026-10-18)); agents keep 0.08 for now ("Weapons' and agents' specular" above) |

## Unreal project requirement

Interchange imports meshes as **Nanite**. Nanite needs **DirectX 12 + Shader Model 6**; without it Unreal draws a
simplified fallback mesh (railings become thick blobs, some surfaces vanish). `unreal/Sandbox/Config/DefaultEngine.ini`
enables both.

## Sources

- ValveResourceFormat (MIT): `Renderer/Shaders/complex.frag.slang` (also the masked model tint, and the static
  overlays' Mod2x: raw colour, `mix(0.5, colour, alpha)`),
  `Renderer/Shaders/common/utils.slang` (`ApplyBlendModulation`) — https://github.com/ValveResourceFormat/ValveResourceFormat
- Unreal Engine 5.8 source (installed with the engine): `Renderer/Private/DecalRenderingCommon.cpp` (decal blend
  modes on DBuffer platforms), `Shaders/Private/DBufferDecalShared.ush` (`ApplyDBufferData`),
  `Renderer/Private/TranslucentRendering.cpp` and `Shaders/Private/BasePassPixelShader.usf` (the Modulate blend)
- Valve's shaders decompiled by Source 2 Viewer, in SteamDatabase's GameTracking-CS2:
  `game/csgo/shaders_vulkan_dir/shaders/vfx/<shader>.slang` (parameter declarations and defaults, each shader's
  default variant) — https://github.com/SteamDatabase/GameTracking-CS2
- CS2 ground truth: de_mirage CT spawn screenshot vs Unreal render (`test-data/shots/compare_de_mirage_ct0.png`,
  local only).
