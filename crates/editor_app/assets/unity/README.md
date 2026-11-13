# Unity sprite masks

These 256 × 256, top-to-bottom, 8-bit alpha masks are lossless copies of the
alpha channels of `MusicGame2Ds/Assets/Images/{SolidDiamond,HollowDiamond,
SemiFilledDiamond}.png`. Every visible source pixel is white, so a white texture
with the original alpha reproduces the source sprite and can receive the song's
element tint without an image decoder dependency.

The editor uses SolidDiamond for notes and HollowDiamond/SemiFilledDiamond for
idle/pressed receptors, as assigned by `note.prefab` and `Game.unity`. Selection
outlines, beat grids and an optional waveform remain editing aids. Unity's
native preview is responsible for runtime skins, camera effects and rendering.

Geometry sources:

- `Game.unity`: `keys` scale `(0.630315, 0.6771625)`, key local scale `(0.23,
  0.13)`, key local x pitch `0.6285`, local y `0.423`, parent y `-1.668`,
  orthographic camera half-height `2`.
- `Nota.cs`: note width matches the receptor, diamond aspect `0.13 / 0.23`,
  hold tail width `0.08`, element tint and alpha gradient `0.40` to `0.15`.
- `CambiarSprite.cs`: idle tint alpha `0.50`, pressed tint
  `Lerp(elementsColor, white, 0.80)`, and a single letter prompt.

The editing canvas preserves those sprite proportions and relative lane
spacing. Its time zoom and its width adapt to the editor viewport; it is not a
pixel-for-pixel Unity render.
