export interface Picture {
  width: number;
  height: number;
  /** Red, green, blue and alpha of each pixel. */
  data: Uint8Array;
}

/** Area-averaging downscaler: integrates exact fractional pixel coverage for crisp text and photos. */
export function downscale(image: Picture, targetWidth: number, targetHeight: number): Picture {
  const { width: srcW, height: srcH, data: src } = image;
  if (srcW === targetWidth && srcH === targetHeight) return image;
  const dst = new Uint8Array(targetWidth * targetHeight * 4);
  const scaleX = srcW / targetWidth;
  const scaleY = srcH / targetHeight;

  for (let dy = 0; dy < targetHeight; dy++) {
    const sy0 = dy * scaleY;
    const sy1 = Math.min(srcH, (dy + 1) * scaleY);
    const iy0 = Math.floor(sy0);
    const iy1 = Math.min(srcH - 1, Math.ceil(sy1) - 1);

    for (let dx = 0; dx < targetWidth; dx++) {
      const sx0 = dx * scaleX;
      const sx1 = Math.min(srcW, (dx + 1) * scaleX);
      const ix0 = Math.floor(sx0);
      const ix1 = Math.min(srcW - 1, Math.ceil(sx1) - 1);

      let r = 0;
      let g = 0;
      let b = 0;
      let a = 0;
      let weightSum = 0;

      for (let sy = iy0; sy <= iy1; sy++) {
        const wy = Math.min(sy1, sy + 1) - Math.max(sy0, sy);
        const rowOffset = sy * srcW;
        for (let sx = ix0; sx <= ix1; sx++) {
          const wx = Math.min(sx1, sx + 1) - Math.max(sx0, sx);
          const w = wx * wy;
          const idx = (rowOffset + sx) * 4;
          r += (src[idx] ?? 0) * w;
          g += (src[idx + 1] ?? 0) * w;
          b += (src[idx + 2] ?? 0) * w;
          a += (src[idx + 3] ?? 255) * w;
          weightSum += w;
        }
      }

      const out = (dy * targetWidth + dx) * 4;
      const inv = weightSum > 0 ? 1 / weightSum : 1;
      dst[out] = Math.round(r * inv);
      dst[out + 1] = Math.round(g * inv);
      dst[out + 2] = Math.round(b * inv);
      dst[out + 3] = Math.round(a * inv);
    }
  }
  return { width: targetWidth, height: targetHeight, data: dst };
}
