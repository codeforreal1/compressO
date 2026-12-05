import { core } from '@tauri-apps/api'
import { useCallback, useEffect, useRef, useState } from 'react'

import { useImagePreview } from '@/hooks/useImagePreview'
import type { VideoWatermarkConfig, WatermarkBounds } from '@/types/app'
import { cn } from '@/utils/tailwind'
import {
  evaluateWatermarkFrame,
  FULL_WATERMARK_BOUNDS,
  isCustomWatermarkBounds,
  isTimeInWatermarkRanges,
  normalizeWatermarkBounds,
  type WatermarkTimeRange,
} from '@/utils/watermark'

type ResizeCorner = 'nw' | 'ne' | 'sw' | 'se'
type BoundsHandle = ResizeCorner | 'n' | 's' | 'w' | 'e'

type DragSession =
  | {
      mode: 'move'
      startClientX: number
      startClientY: number
      startX: number
      startY: number
      width: number
      heightFraction: number
    }
  | {
      mode: 'resize'
      corner: ResizeCorner
      startClientX: number
      startClientY: number
      startX: number
      startY: number
      startWidth: number
      startHeightFraction: number
      containerWidth: number
      containerHeight: number
      imageAspect: number
    }
  | {
      mode: 'moveBounds'
      startClientX: number
      startClientY: number
      startBounds: WatermarkBounds
    }
  | {
      mode: 'resizeBounds'
      handle: BoundsHandle
      startClientX: number
      startClientY: number
      startBounds: WatermarkBounds
    }

type WatermarkOverlayProps = {
  config: Omit<VideoWatermarkConfig, 'timeRanges'> & {
    timeRanges?: readonly WatermarkTimeRange[] | null
  }
  isEditMode: boolean
  mediaElement?: HTMLMediaElement | null
  onChange?: (
    updates: Pick<VideoWatermarkConfig, 'x' | 'y' | 'width'> & {
      dynamicBounds?: WatermarkBounds | null
    },
  ) => void
}

const MIN_WIDTH_RATIO = 0.05
const MAX_WIDTH_RATIO = 1
const MIN_BOUNDS_SIZE = 0.1

function clamp(value: number, min: number, max: number) {
  return Math.min(Math.max(value, min), max)
}

/**
 * Clamps watermark width/height fractions so the scaled watermark never exceeds its active
 * region (either the full video or `dynamicBounds`), matching `ffmpeg.rs`.
 */
function getClampedWatermarkSize(
  requestedWidth: number,
  containerWidth: number,
  containerHeight: number,
  imageAspect: number | null,
  fallbackHeightFraction: number,
  bounds?: WatermarkBounds | null,
) {
  const maxWidth = bounds ? clamp(bounds.width, 0.02, 1) : 1
  const maxHeight = bounds ? clamp(bounds.height, 0.02, 1) : 1
  const safeWidth = clamp(requestedWidth, 0.02, 1)
  if (
    containerWidth > 0 &&
    containerHeight > 0 &&
    imageAspect &&
    imageAspect > 0
  ) {
    const containerAspect = containerWidth / containerHeight
    const maxWidthForHeight = (imageAspect / containerAspect) * maxHeight
    const minW = Math.min(0.01, maxWidth)
    const minH = Math.min(0.01, maxHeight)
    const widthFraction = clamp(
      Math.min(safeWidth, maxWidth, maxWidthForHeight),
      minW,
      maxWidth,
    )
    const heightFraction = clamp(
      (widthFraction * containerAspect) / imageAspect,
      minH,
      maxHeight,
    )
    return { widthFraction, heightFraction }
  }
  return {
    widthFraction: Math.min(safeWidth, maxWidth),
    heightFraction: clamp(
      fallbackHeightFraction,
      Math.min(0.01, maxHeight),
      maxHeight,
    ),
  }
}

function WatermarkOverlay({
  config,
  isEditMode,
  mediaElement,
  onChange,
}: WatermarkOverlayProps) {
  const containerRef = useRef<HTMLDivElement | null>(null)
  const itemRef = useRef<HTMLDivElement | null>(null)
  const imgRef = useRef<HTMLImageElement | null>(null)
  const dragSessionRef = useRef<DragSession | null>(null)
  const onChangeRef = useRef(onChange)
  onChangeRef.current = onChange
  const configRef = useRef(config)
  configRef.current = config

  const [draft, setDraft] = useState<{
    x: number
    y: number
    width: number
  } | null>(null)
  const [boundsDraft, setBoundsDraft] = useState<WatermarkBounds | null>(null)
  const [heightFraction, setHeightFraction] = useState(0.2)
  const [containerSize, setContainerSize] = useState<{
    width: number
    height: number
  } | null>(null)
  const [imageAspect, setImageAspect] = useState<number | null>(null)

  const decodedPreview = useImagePreview(config.imagePath, config.imagePath)
  const previewSrc =
    decodedPreview ??
    (config.imagePath ? core.convertFileSrc(config.imagePath) : undefined)

  const activeX = draft?.x ?? config.x
  const activeY = draft?.y ?? config.y
  const activeWidth = draft?.width ?? config.width
  const activeBounds = normalizeWatermarkBounds(
    boundsDraft ?? (config.isDynamic ? config.dynamicBounds : null),
  )
  const activeBoundsRef = useRef(activeBounds)
  activeBoundsRef.current = activeBounds

  const measureGeometry = useCallback(() => {
    const container = containerRef.current
    const item = itemRef.current
    if (!container || !item) return null
    const containerRect = container.getBoundingClientRect()
    const itemRect = item.getBoundingClientRect()
    if (containerRect.width > 0 && containerRect.height > 0) {
      setContainerSize((prev) =>
        prev &&
        Math.abs(prev.width - containerRect.width) <= 0.5 &&
        Math.abs(prev.height - containerRect.height) <= 0.5
          ? prev
          : { width: containerRect.width, height: containerRect.height },
      )
    }
    const img = imgRef.current
    if (img && img.naturalWidth > 0 && img.naturalHeight > 0) {
      const nextAspect = img.naturalWidth / img.naturalHeight
      setImageAspect((prev) =>
        prev && Math.abs(prev - nextAspect) <= 0.001 ? prev : nextAspect,
      )
    }
    if (containerRect.height <= 0 || itemRect.height <= 0) return null
    const next = itemRect.height / containerRect.height
    setHeightFraction((prev) => (Math.abs(prev - next) > 0.001 ? next : prev))
    return next
  }, [])

  const getGeometry = useCallback(() => {
    const container = containerRef.current
    const item = itemRef.current
    if (!container || !item) return null
    const containerRect = container.getBoundingClientRect()
    const itemRect = item.getBoundingClientRect()
    if (containerRect.width <= 0 || containerRect.height <= 0) return null
    const imageAspect =
      itemRect.width > 0 && itemRect.height > 0
        ? itemRect.width / itemRect.height
        : 1
    const heightFraction =
      itemRect.height > 0 ? itemRect.height / containerRect.height : 0.2
    return {
      containerWidth: containerRect.width,
      containerHeight: containerRect.height,
      imageAspect,
      heightFraction,
    }
  }, [])

  const applyTimedOverlay = useCallback(
    (timeSeconds: number) => {
      const item = itemRef.current
      const container = containerRef.current
      const cfg = configRef.current
      if (!item || !container) return

      const inTimeRange = isTimeInWatermarkRanges(timeSeconds, cfg.timeRanges)

      if (!cfg.isDynamic) {
        if (isEditMode) {
          item.style.visibility = 'visible'
          item.style.opacity = inTimeRange ? '1' : '0.28'
        } else {
          item.style.visibility = inTimeRange ? 'visible' : 'hidden'
          item.style.opacity = '1'
        }
        return
      }

      const containerRect = container.getBoundingClientRect()
      const itemRect = item.getBoundingClientRect()
      const img = imgRef.current
      const liveAspect =
        img && img.naturalWidth > 0 && img.naturalHeight > 0
          ? img.naturalWidth / img.naturalHeight
          : itemRect.width > 0 && itemRect.height > 0
            ? itemRect.width / itemRect.height
            : null
      const fallbackH =
        containerRect.height > 0 && itemRect.height > 0
          ? itemRect.height / containerRect.height
          : 0.2
      const liveBounds = activeBoundsRef.current
      const { widthFraction, heightFraction: clampedH } =
        getClampedWatermarkSize(
          cfg.width ?? 0.2,
          containerRect.width,
          containerRect.height,
          liveAspect,
          fallbackH,
          liveBounds,
        )
      item.style.width = `${widthFraction * 100}%`
      const frame = evaluateWatermarkFrame(
        { ...cfg, dynamicBounds: liveBounds },
        timeSeconds,
        widthFraction,
        clampedH,
      )
      item.style.left = `${frame.leftFraction * 100}%`
      item.style.top = `${frame.topFraction * 100}%`
      if (isEditMode && !inTimeRange) {
        item.style.visibility = 'visible'
        item.style.opacity = '0.28'
      } else {
        item.style.visibility = frame.visible ? 'visible' : 'hidden'
        item.style.opacity = '1'
      }
    },
    [isEditMode],
  )

  useEffect(() => {
    const container = containerRef.current
    const item = itemRef.current
    if (!container || !item || typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(() => {
      measureGeometry()
      if (configRef.current.isDynamic || configRef.current.timeRanges?.length) {
        applyTimedOverlay(mediaElement?.currentTime ?? 0)
      }
    })
    observer.observe(container)
    observer.observe(item)
    return () => observer.disconnect()
  }, [mediaElement, measureGeometry, applyTimedOverlay])

  const hasTimeRanges = Boolean(
    config.timeRanges && config.timeRanges.length > 0,
  )
  const isTimed = Boolean(config.isDynamic || hasTimeRanges)

  // Drive smooth 60fps preview updates while playing & immediate visibility/position updates on seek
  useEffect(() => {
    const item = itemRef.current
    if (!isTimed) {
      if (item) {
        item.style.visibility = 'visible'
        item.style.opacity = '1'
      }
      return
    }

    const currentTime = mediaElement?.currentTime ?? 0
    applyTimedOverlay(currentTime)

    if (!mediaElement) return

    let rafId: number | null = null
    const tick = () => {
      applyTimedOverlay(mediaElement.currentTime)
      if (!mediaElement.paused && !mediaElement.ended) {
        rafId = requestAnimationFrame(tick)
      } else {
        rafId = null
      }
    }

    const startLoop = () => {
      if (rafId == null) {
        rafId = requestAnimationFrame(tick)
      }
    }
    const stopLoop = () => {
      if (rafId != null) {
        cancelAnimationFrame(rafId)
        rafId = null
      }
      applyTimedOverlay(mediaElement.currentTime)
    }
    const handleSeekOrUpdate = () => {
      applyTimedOverlay(mediaElement.currentTime)
    }

    if (!mediaElement.paused && !mediaElement.ended) {
      startLoop()
    }

    mediaElement.addEventListener('play', startLoop)
    mediaElement.addEventListener('pause', stopLoop)
    mediaElement.addEventListener('ended', stopLoop)
    mediaElement.addEventListener('seeked', handleSeekOrUpdate)
    mediaElement.addEventListener('timeupdate', handleSeekOrUpdate)

    return () => {
      if (rafId != null) {
        cancelAnimationFrame(rafId)
      }
      mediaElement.removeEventListener('play', startLoop)
      mediaElement.removeEventListener('pause', stopLoop)
      mediaElement.removeEventListener('ended', stopLoop)
      mediaElement.removeEventListener('seeked', handleSeekOrUpdate)
      mediaElement.removeEventListener('timeupdate', handleSeekOrUpdate)
    }
  }, [mediaElement, isTimed, applyTimedOverlay])

  // Re-evaluate immediately when dynamic settings, bounds, size, or time ranges change while paused
  useEffect(() => {
    if (!isTimed) return
    void config.dynamicMode
    void config.dynamicInterval
    void config.dynamicSpeed
    void config.dynamicSeed
    void config.dynamicStartFromCenter
    void config.dynamicBounds
    void boundsDraft
    void config.width
    void config.timeRanges
    void previewSrc
    applyTimedOverlay(mediaElement?.currentTime ?? 0)
  }, [
    mediaElement,
    isTimed,
    config.dynamicMode,
    config.dynamicInterval,
    config.dynamicSpeed,
    config.dynamicSeed,
    config.dynamicStartFromCenter,
    config.dynamicBounds,
    boundsDraft,
    config.width,
    config.timeRanges,
    previewSrc,
    applyTimedOverlay,
  ])

  const startMove = useCallback(
    (e: React.PointerEvent) => {
      if (!isEditMode || configRef.current.isDynamic) return
      e.preventDefault()
      e.stopPropagation()
      const geometry = getGeometry()
      if (!geometry) return
      dragSessionRef.current = {
        mode: 'move',
        startClientX: e.clientX,
        startClientY: e.clientY,
        startX: activeX,
        startY: activeY,
        width: activeWidth,
        heightFraction: geometry.heightFraction,
      }
    },
    [isEditMode, getGeometry, activeX, activeY, activeWidth],
  )

  const startResize = useCallback(
    (corner: ResizeCorner, e: React.PointerEvent) => {
      if (!isEditMode) return
      e.preventDefault()
      e.stopPropagation()
      const geometry = getGeometry()
      if (!geometry) return
      const item = itemRef.current
      const container = containerRef.current
      const itemRect = item?.getBoundingClientRect()
      const containerRect = container?.getBoundingClientRect()
      const currentX =
        configRef.current.isDynamic &&
        itemRect &&
        containerRect &&
        containerRect.width > 0
          ? (itemRect.left - containerRect.left) / containerRect.width
          : activeX
      const currentY =
        configRef.current.isDynamic &&
        itemRect &&
        containerRect &&
        containerRect.height > 0
          ? (itemRect.top - containerRect.top) / containerRect.height
          : activeY
      dragSessionRef.current = {
        mode: 'resize',
        corner,
        startClientX: e.clientX,
        startClientY: e.clientY,
        startX: currentX,
        startY: currentY,
        startWidth: activeWidth,
        startHeightFraction: geometry.heightFraction,
        containerWidth: geometry.containerWidth,
        containerHeight: geometry.containerHeight,
        imageAspect: geometry.imageAspect,
      }
    },
    [isEditMode, getGeometry, activeX, activeY, activeWidth],
  )

  const startBoundsMove = useCallback(
    (e: React.PointerEvent) => {
      if (!isEditMode || !configRef.current.isDynamic) return
      e.preventDefault()
      e.stopPropagation()
      dragSessionRef.current = {
        mode: 'moveBounds',
        startClientX: e.clientX,
        startClientY: e.clientY,
        startBounds: activeBoundsRef.current,
      }
    },
    [isEditMode],
  )

  const startBoundsResize = useCallback(
    (handle: BoundsHandle, e: React.PointerEvent) => {
      if (!isEditMode || !configRef.current.isDynamic) return
      e.preventDefault()
      e.stopPropagation()
      dragSessionRef.current = {
        mode: 'resizeBounds',
        handle,
        startClientX: e.clientX,
        startClientY: e.clientY,
        startBounds: activeBoundsRef.current,
      }
    },
    [isEditMode],
  )

  useEffect(() => {
    if (!isEditMode) {
      dragSessionRef.current = null
      setDraft(null)
      setBoundsDraft(null)
      return
    }

    const computeNext = (clientX: number, clientY: number) => {
      const session = dragSessionRef.current
      const container = containerRef.current
      if (!session || !container) return null

      if (session.mode === 'moveBounds') {
        const rect = container.getBoundingClientRect()
        if (rect.width <= 0 || rect.height <= 0) return null
        const dx = (clientX - session.startClientX) / rect.width
        const dy = (clientY - session.startClientY) / rect.height
        return {
          kind: 'bounds' as const,
          bounds: {
            x: clamp(
              session.startBounds.x + dx,
              0,
              Math.max(0, 1 - session.startBounds.width),
            ),
            y: clamp(
              session.startBounds.y + dy,
              0,
              Math.max(0, 1 - session.startBounds.height),
            ),
            width: session.startBounds.width,
            height: session.startBounds.height,
          },
        }
      }

      if (session.mode === 'resizeBounds') {
        const rect = container.getBoundingClientRect()
        if (rect.width <= 0 || rect.height <= 0) return null
        const dx = (clientX - session.startClientX) / rect.width
        const dy = (clientY - session.startClientY) / rect.height
        const s = session.startBounds
        let left = s.x
        let right = s.x + s.width
        let top = s.y
        let bottom = s.y + s.height

        if (
          session.handle === 'w' ||
          session.handle === 'nw' ||
          session.handle === 'sw'
        ) {
          left = clamp(s.x + dx, 0, right - MIN_BOUNDS_SIZE)
        }
        if (
          session.handle === 'e' ||
          session.handle === 'ne' ||
          session.handle === 'se'
        ) {
          right = clamp(s.x + s.width + dx, left + MIN_BOUNDS_SIZE, 1)
        }
        if (
          session.handle === 'n' ||
          session.handle === 'nw' ||
          session.handle === 'ne'
        ) {
          top = clamp(s.y + dy, 0, bottom - MIN_BOUNDS_SIZE)
        }
        if (
          session.handle === 's' ||
          session.handle === 'sw' ||
          session.handle === 'se'
        ) {
          bottom = clamp(s.y + s.height + dy, top + MIN_BOUNDS_SIZE, 1)
        }

        return {
          kind: 'bounds' as const,
          bounds: {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
          },
        }
      }

      if (session.mode === 'move') {
        const rect = container.getBoundingClientRect()
        if (rect.width <= 0 || rect.height <= 0) return null
        const dx = (clientX - session.startClientX) / rect.width
        const dy = (clientY - session.startClientY) / rect.height
        return {
          kind: 'watermark' as const,
          watermark: {
            x: clamp(session.startX + dx, 0, Math.max(0, 1 - session.width)),
            y: clamp(
              session.startY + dy,
              0,
              Math.max(0, 1 - session.heightFraction),
            ),
            width: session.width,
          },
        }
      }

      const dx = (clientX - session.startClientX) / session.containerWidth
      const dy = (clientY - session.startClientY) / session.containerHeight
      const containerAspect = session.containerWidth / session.containerHeight
      const widthToHeight = containerAspect / session.imageAspect

      const isLeft = session.corner === 'nw' || session.corner === 'sw'
      const isTop = session.corner === 'nw' || session.corner === 'ne'

      const anchorRight = session.startX + session.startWidth
      const anchorBottom = session.startY + session.startHeightFraction

      const maxWidthByHorizontal = isLeft
        ? anchorRight
        : MAX_WIDTH_RATIO - session.startX
      const maxHeightByVertical = isTop ? anchorBottom : 1 - session.startY
      const maxWidthByVertical = maxHeightByVertical / widthToHeight
      const maxWidth = clamp(
        Math.min(
          maxWidthByHorizontal,
          maxHeightByVertical > 0 ? maxWidthByVertical : MAX_WIDTH_RATIO,
          MAX_WIDTH_RATIO,
        ),
        MIN_WIDTH_RATIO,
        MAX_WIDTH_RATIO,
      )

      const widthFromX = isLeft
        ? session.startWidth - dx
        : session.startWidth + dx
      const widthFromY =
        (isTop
          ? session.startHeightFraction - dy
          : session.startHeightFraction + dy) / widthToHeight
      const proposedWidth =
        Math.abs(dx) >= Math.abs(dy) ? widthFromX : widthFromY
      const nextWidth = clamp(proposedWidth, MIN_WIDTH_RATIO, maxWidth)
      const nextHeightFraction = nextWidth * widthToHeight

      const nextX = isLeft
        ? clamp(anchorRight - nextWidth, 0, Math.max(0, 1 - nextWidth))
        : session.startX
      const nextY = isTop
        ? clamp(
            anchorBottom - nextHeightFraction,
            0,
            Math.max(0, 1 - nextHeightFraction),
          )
        : session.startY

      return {
        kind: 'watermark' as const,
        watermark: { x: nextX, y: nextY, width: nextWidth },
      }
    }

    const handlePointerMove = (e: PointerEvent) => {
      const next = computeNext(e.clientX, e.clientY)
      if (!next) return
      if (next.kind === 'bounds') {
        setBoundsDraft(next.bounds)
        return
      }
      setDraft(next.watermark)
      if (configRef.current.isDynamic) {
        onChangeRef.current?.({
          x: configRef.current.x,
          y: configRef.current.y,
          width: next.watermark.width,
        })
      }
    }

    const handlePointerUp = (e: PointerEvent) => {
      if (!dragSessionRef.current) return
      const next = computeNext(e.clientX, e.clientY)
      dragSessionRef.current = null
      setDraft(null)
      setBoundsDraft(null)
      if (!next) return
      if (next.kind === 'bounds') {
        const cleaned = isCustomWatermarkBounds(next.bounds)
          ? next.bounds
          : FULL_WATERMARK_BOUNDS
        onChangeRef.current?.({
          x: configRef.current.x,
          y: configRef.current.y,
          width: configRef.current.width,
          dynamicBounds: isCustomWatermarkBounds(cleaned) ? cleaned : null,
        })
        return
      }
      if (configRef.current.isDynamic) {
        onChangeRef.current?.({
          x: configRef.current.x,
          y: configRef.current.y,
          width: next.watermark.width,
        })
      } else {
        onChangeRef.current?.(next.watermark)
      }
    }

    const handleWindowBlur = () => {
      if (!dragSessionRef.current) return
      dragSessionRef.current = null
      setDraft(null)
      setBoundsDraft(null)
    }

    window.addEventListener('pointermove', handlePointerMove)
    window.addEventListener('pointerup', handlePointerUp)
    window.addEventListener('pointercancel', handlePointerUp)
    window.addEventListener('blur', handleWindowBlur)
    return () => {
      window.removeEventListener('pointermove', handlePointerMove)
      window.removeEventListener('pointerup', handlePointerUp)
      window.removeEventListener('pointercancel', handlePointerUp)
      window.removeEventListener('blur', handleWindowBlur)
    }
  }, [isEditMode])

  if (!previewSrc) return null

  const { widthFraction: clampedWidth, heightFraction: clampedHeight } =
    getClampedWatermarkSize(
      activeWidth,
      containerSize?.width ?? 0,
      containerSize?.height ?? 0,
      imageAspect,
      heightFraction,
      config.isDynamic ? activeBounds : null,
    )
  const clampedStaticX = clamp(activeX, 0, Math.max(0, 1 - clampedWidth))
  const clampedStaticY = clamp(activeY, 0, Math.max(0, 1 - clampedHeight))

  const currentTime = mediaElement?.currentTime ?? 0
  const inTimeRange = isTimeInWatermarkRanges(currentTime, config.timeRanges)
  const dynamicFrame = config.isDynamic
    ? evaluateWatermarkFrame(
        { ...config, dynamicBounds: activeBounds },
        currentTime,
        clampedWidth,
        clampedHeight,
      )
    : null
  const isInitialVisible =
    isEditMode && !inTimeRange
      ? true
      : dynamicFrame
        ? dynamicFrame.visible
        : inTimeRange
  const initialOpacity = isEditMode && !inTimeRange ? 0.28 : 1
  const showBoundsEditor = isEditMode && Boolean(config.isDynamic)

  return (
    <div
      ref={containerRef}
      className="absolute inset-0 z-[15] overflow-hidden pointer-events-none"
    >
      {showBoundsEditor ? (
        <div
          onPointerDown={startBoundsMove}
          onClick={(e) => e.stopPropagation()}
          style={{
            left: `${activeBounds.x * 100}%`,
            top: `${activeBounds.y * 100}%`,
            width: `${activeBounds.width * 100}%`,
            height: `${activeBounds.height * 100}%`,
            boxShadow: '0 0 0 9999px rgba(0, 0, 0, 0.5)',
          }}
          className={cn(
            'absolute z-[1] pointer-events-auto border border-white/40 transition-colors',
            isCustomWatermarkBounds(activeBounds)
              ? 'cursor-move'
              : 'cursor-default',
          )}
        >
          {/* Full-edge resize lines (matching cropper lines) */}
          <div
            onPointerDown={(e) => startBoundsResize('n', e)}
            className="group/line absolute -top-1 left-2 right-2 h-2.5 cursor-ns-resize flex items-center"
          >
            <div className="w-full h-px bg-transparent group-hover/line:bg-white transition-colors" />
          </div>
          <div
            onPointerDown={(e) => startBoundsResize('s', e)}
            className="group/line absolute -bottom-1 left-2 right-2 h-2.5 cursor-ns-resize flex items-center"
          >
            <div className="w-full h-px bg-transparent group-hover/line:bg-white transition-colors" />
          </div>
          <div
            onPointerDown={(e) => startBoundsResize('w', e)}
            className="group/line absolute -left-1 top-2 bottom-2 w-2.5 cursor-ew-resize flex justify-center"
          >
            <div className="h-full w-px bg-transparent group-hover/line:bg-white transition-colors" />
          </div>
          <div
            onPointerDown={(e) => startBoundsResize('e', e)}
            className="group/line absolute -right-1 top-2 bottom-2 w-2.5 cursor-ew-resize flex justify-center"
          >
            <div className="h-full w-px bg-transparent group-hover/line:bg-white transition-colors" />
          </div>

          {/* 4 corner square handles (matching react-advanced-cropper 10x10 white squares) */}
          <div
            onPointerDown={(e) => startBoundsResize('nw', e)}
            className="absolute top-0 left-0 w-2.5 h-2.5 bg-white shadow-sm cursor-nwse-resize"
          />
          <div
            onPointerDown={(e) => startBoundsResize('ne', e)}
            className="absolute top-0 right-0 w-2.5 h-2.5 bg-white shadow-sm cursor-nesw-resize"
          />
          <div
            onPointerDown={(e) => startBoundsResize('sw', e)}
            className="absolute bottom-0 left-0 w-2.5 h-2.5 bg-white shadow-sm cursor-nesw-resize"
          />
          <div
            onPointerDown={(e) => startBoundsResize('se', e)}
            className="absolute bottom-0 right-0 w-2.5 h-2.5 bg-white shadow-sm cursor-nwse-resize"
          />

          {/* 4 edge midpoint square handles */}
          <div
            onPointerDown={(e) => startBoundsResize('n', e)}
            className="absolute top-0 left-1/2 -translate-x-1/2 w-2.5 h-2.5 bg-white shadow-sm cursor-ns-resize"
          />
          <div
            onPointerDown={(e) => startBoundsResize('s', e)}
            className="absolute bottom-0 left-1/2 -translate-x-1/2 w-2.5 h-2.5 bg-white shadow-sm cursor-ns-resize"
          />
          <div
            onPointerDown={(e) => startBoundsResize('w', e)}
            className="absolute left-0 top-1/2 -translate-y-1/2 w-2.5 h-2.5 bg-white shadow-sm cursor-ew-resize"
          />
          <div
            onPointerDown={(e) => startBoundsResize('e', e)}
            className="absolute right-0 top-1/2 -translate-y-1/2 w-2.5 h-2.5 bg-white shadow-sm cursor-ew-resize"
          />
        </div>
      ) : null}
      <div
        ref={itemRef}
        onPointerDown={startMove}
        onClick={(e) => {
          if (isEditMode) e.stopPropagation()
        }}
        style={{
          left: `${(dynamicFrame?.leftFraction ?? clampedStaticX) * 100}%`,
          top: `${(dynamicFrame?.topFraction ?? clampedStaticY) * 100}%`,
          width: `${clampedWidth * 100}%`,
          visibility: isInitialVisible ? 'visible' : 'hidden',
          opacity: initialOpacity,
        }}
        className={cn(
          'absolute z-[2]',
          isEditMode &&
            !config.isDynamic &&
            'pointer-events-auto select-none cursor-move outline-1 outline-dashed outline-primary',
          isEditMode &&
            config.isDynamic &&
            'pointer-events-none select-none outline-1 outline-dashed outline-primary',
        )}
      >
        <img
          ref={imgRef}
          src={previewSrc}
          alt=""
          draggable={false}
          onLoad={() => {
            measureGeometry()
            if (
              configRef.current.isDynamic ||
              configRef.current.timeRanges?.length
            ) {
              applyTimedOverlay(mediaElement?.currentTime ?? 0)
            }
          }}
          className="block w-full h-auto pointer-events-none select-none"
          style={{
            opacity: clamp(config.opacity, 0, 100) / 100,
            filter: `saturate(${clamp(config.saturation, 0, 200) / 100})`,
          }}
        />
        {isEditMode ? (
          <>
            <div
              onPointerDown={(e) => startResize('nw', e)}
              className="pointer-events-auto absolute -top-1.5 -left-1.5 w-3 h-3 rounded-full bg-white border-2 border-primary shadow-sm cursor-nwse-resize"
            />
            <div
              onPointerDown={(e) => startResize('ne', e)}
              className="pointer-events-auto absolute -top-1.5 -right-1.5 w-3 h-3 rounded-full bg-white border-2 border-primary shadow-sm cursor-nesw-resize"
            />
            <div
              onPointerDown={(e) => startResize('sw', e)}
              className="pointer-events-auto absolute -bottom-1.5 -left-1.5 w-3 h-3 rounded-full bg-white border-2 border-primary shadow-sm cursor-nesw-resize"
            />
            <div
              onPointerDown={(e) => startResize('se', e)}
              className="pointer-events-auto absolute -bottom-1.5 -right-1.5 w-3 h-3 rounded-full bg-white border-2 border-primary shadow-sm cursor-nwse-resize"
            />
          </>
        ) : null}
      </div>
    </div>
  )
}

export default WatermarkOverlay
