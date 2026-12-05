import type { VideoWatermarkConfig } from '@/types/app'

export type DynamicWatermarkFrame = {
  leftFraction: number
  topFraction: number
  visible: boolean
}

function clamp(value: number, min: number, max: number) {
  return Math.min(Math.max(value, min), max)
}

function fract(value: number) {
  const abs = Math.abs(value)
  return abs - Math.floor(abs)
}

function hash01(step: number, factor: number) {
  return fract(Math.sin((step + 1) * factor) * 43758.5453)
}

/**
 * Computes a pseudo-random `(rx, ry)` in `[0, 1]^2` for `step` such that consecutive steps cycle
 * across disjoint screen regions (Diagonal A -> Diagonal B -> Center) and are never near each
 * other. Matches `separated_jump_exprs` in `src-tauri/src/core/ffmpeg.rs`.
 */
function separatedJumpPosition(
  step: number,
  seed: number,
  startFromCenter: boolean,
) {
  if (startFromCenter && step === 0) {
    return { rx: 0.5, ry: 0.5 }
  }
  const group = startFromCenter
    ? (step - 1) % 3
    : (step + Math.floor(Math.abs(seed))) % 3
  const pick = hash01(step, 31.415 + seed * 1.73) >= 0.5 ? 1 : 0
  const ux = hash01(step, 12.9898 + seed * 1.37)
  const uy = hash01(step, 78.233 + seed * 2.91)

  if (group === 0) {
    // Diagonal A: Top-Left [0..0.28]^2 or Bottom-Right [0.72..1]^2
    const base = pick === 0 ? 0 : 0.72
    return { rx: base + 0.28 * ux, ry: base + 0.28 * uy }
  }
  if (group === 1) {
    // Diagonal B: Top-Right [0.72..1]x[0..0.28] or Bottom-Left [0..0.28]x[0.72..1]
    return {
      rx: (pick === 0 ? 0.72 : 0) + 0.28 * ux,
      ry: (pick === 0 ? 0 : 0.72) + 0.28 * uy,
    }
  }
  // Center region [0.42..0.58]^2
  return { rx: 0.42 + 0.16 * ux, ry: 0.42 + 0.16 * uy }
}

/**
 * Evaluates the watermark's position and visibility at `timeSeconds`.
 * Matches the FFmpeg filter expressions in `src-tauri/src/core/ffmpeg.rs`.
 */
export function evaluateWatermarkFrame(
  config: VideoWatermarkConfig,
  timeSeconds: number,
  widthFraction: number,
  heightFraction: number,
): DynamicWatermarkFrame {
  const clampedW = clamp(widthFraction, 0.02, 1)
  const clampedH = clamp(heightFraction, 0.01, 1)

  if (!config.isDynamic) {
    return {
      leftFraction: clamp(config.x, 0, Math.max(0, 1 - clampedW)),
      topFraction: clamp(config.y, 0, Math.max(0, 1 - clampedH)),
      visible: true,
    }
  }

  const t = Math.max(0, Number.isFinite(timeSeconds) ? timeSeconds : 0)
  const interval = clamp(config.dynamicInterval ?? 3, 1, 30)
  const speed = clamp(config.dynamicSpeed ?? 1, 0.2, 5)
  const seed = Number.isFinite(config.dynamicSeed)
    ? (config.dynamicSeed ?? 1)
    : 1
  const mode = config.dynamicMode ?? 'randomJump'
  const startFromCenter = config.dynamicStartFromCenter ?? true

  let rx = 0.05
  let ry = 0.05
  let visible = true

  if (mode === 'randomJump') {
    const step = Math.floor(t / interval)
    ;({ rx, ry } = separatedJumpPosition(step, seed, startFromCenter))
  } else if (mode === 'bounce') {
    const px = 8.0 / speed
    const py = 5.3 / speed
    const seedInt = Math.floor(Math.abs(seed))
    const ox = startFromCenter
      ? seedInt % 2 === 0
        ? 0.25
        : 0.75
      : fract(seed * 0.173)
    const oy = startFromCenter
      ? Math.floor(seedInt / 2) % 2 === 0
        ? 0.25
        : 0.75
      : fract(seed * 0.317)
    const vx = t / px + ox
    const vy = t / py + oy
    rx = Math.abs(2 * (vx - Math.floor(vx + 0.5)))
    ry = Math.abs(2 * (vy - Math.floor(vy + 0.5)))
  } else if (mode === 'cornerHop') {
    const step = Math.floor(t / interval)
    if (startFromCenter && step === 0) {
      rx = 0.5
      ry = 0.5
    } else {
      const col = Math.floor(hash01(step, 39.346 + seed * 1.93) * 3)
      const isBottom = (step + Math.floor(Math.abs(seed))) % 2 === 1
      rx = col === 0 ? 0.04 : col === 1 ? 0.5 : 0.96
      ry = isBottom ? 0.96 : 0.04
    }
  } else if (mode === 'pulse') {
    const step = Math.floor(t / interval)
    ;({ rx, ry } = separatedJumpPosition(step, seed, startFromCenter))
    const cycleFrac = (t % interval) / interval
    const startFrac = step === 0 ? 0 : 0.55 * hash01(step, 51.17 + seed * 3.13)
    visible = cycleFrac >= startFrac && cycleFrac <= startFrac + 0.35
  }

  return {
    leftFraction: rx * Math.max(0, 1 - clampedW),
    topFraction: ry * Math.max(0, 1 - clampedH),
    visible,
  }
}
