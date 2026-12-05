import { core } from '@tauri-apps/api'
import { useCallback, useEffect, useRef, useState } from 'react'

import { useImagePreview } from '@/hooks/useImagePreview'
import type { VideoWatermarkConfig } from '@/types/app'
import { cn } from '@/utils/tailwind'
import { evaluateWatermarkFrame } from '@/utils/watermark'

type ResizeCorner = 'nw' | 'ne' | 'sw' | 'se'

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

type WatermarkOverlayProps = {
  config: VideoWatermarkConfig
  isEditMode: boolean
  mediaElement?: HTMLMediaElement | null
  onChange?: (updates: Pick<VideoWatermarkConfig, 'x' | 'y' | 'width'>) => void
}

const MIN_WIDTH_RATIO = 0.05
const MAX_WIDTH_RATIO = 1

function clamp(value: number, min: number, max: number) {
  return Math.min(Math.max(value, min), max)
}

/**
 * Clamps watermark width/height fractions so the scaled watermark never exceeds the cropped
 * video container vertically or horizontally (matches `ffmpeg.rs`).
 */
function getClampedWatermarkSize(
  requestedWidth: number,
  containerWidth: number,
  containerHeight: number,
  imageAspect: number | null,
  fallbackHeightFraction: number,
) {
  const safeWidth = clamp(requestedWidth, 0.02, 1)
  if (
    containerWidth > 0 &&
    containerHeight > 0 &&
    imageAspect &&
    imageAspect > 0
  ) {
    const containerAspect = containerWidth / containerHeight
    const maxWidthForHeight = imageAspect / containerAspect
    const widthFraction = clamp(Math.min(safeWidth, maxWidthForHeight), 0.01, 1)
    const heightFraction = clamp(
      (widthFraction * containerAspect) / imageAspect,
      0.01,
      1,
    )
    return { widthFraction, heightFraction }
  }
  return {
    widthFraction: safeWidth,
    heightFraction: clamp(fallbackHeightFraction, 0.01, 1),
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

  const applyDynamicAtTime = useCallback((timeSeconds: number) => {
    const item = itemRef.current
    const container = containerRef.current
    const cfg = configRef.current
    if (!item || !container || !cfg.isDynamic) return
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
    const { widthFraction, heightFraction: clampedH } = getClampedWatermarkSize(
      cfg.width ?? 0.2,
      containerRect.width,
      containerRect.height,
      liveAspect,
      fallbackH,
    )
    item.style.width = `${widthFraction * 100}%`
    const frame = evaluateWatermarkFrame(
      cfg,
      timeSeconds,
      widthFraction,
      clampedH,
    )
    item.style.left = `${frame.leftFraction * 100}%`
    item.style.top = `${frame.topFraction * 100}%`
    item.style.visibility = frame.visible ? 'visible' : 'hidden'
  }, [])

  useEffect(() => {
    const container = containerRef.current
    const item = itemRef.current
    if (!container || !item || typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(() => {
      measureGeometry()
      if (configRef.current.isDynamic) {
        applyDynamicAtTime(mediaElement?.currentTime ?? 0)
      }
    })
    observer.observe(container)
    observer.observe(item)
    return () => observer.disconnect()
  }, [mediaElement, measureGeometry, applyDynamicAtTime])

  // Drive smooth 60fps preview updates while playing & immediate jumps on seek/config changes
  useEffect(() => {
    const item = itemRef.current
    if (!config.isDynamic) {
      if (item) {
        item.style.visibility = 'visible'
      }
      return
    }

    const currentTime = mediaElement?.currentTime ?? 0
    applyDynamicAtTime(currentTime)

    if (!mediaElement) return

    let rafId: number | null = null
    const tick = () => {
      applyDynamicAtTime(mediaElement.currentTime)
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
      applyDynamicAtTime(mediaElement.currentTime)
    }
    const handleSeekOrUpdate = () => {
      applyDynamicAtTime(mediaElement.currentTime)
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
  }, [mediaElement, config.isDynamic, applyDynamicAtTime])

  // Re-evaluate immediately when dynamic pattern/timing/size settings change while paused
  useEffect(() => {
    if (!config.isDynamic) return
    void config.dynamicMode
    void config.dynamicInterval
    void config.dynamicSpeed
    void config.dynamicSeed
    void config.dynamicStartFromCenter
    void config.width
    void previewSrc
    applyDynamicAtTime(mediaElement?.currentTime ?? 0)
  }, [
    mediaElement,
    config.isDynamic,
    config.dynamicMode,
    config.dynamicInterval,
    config.dynamicSpeed,
    config.dynamicSeed,
    config.dynamicStartFromCenter,
    config.width,
    previewSrc,
    applyDynamicAtTime,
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

  useEffect(() => {
    if (!isEditMode) {
      dragSessionRef.current = null
      setDraft(null)
      return
    }

    const computeNext = (clientX: number, clientY: number) => {
      const session = dragSessionRef.current
      const container = containerRef.current
      if (!session || !container) return null

      if (session.mode === 'move') {
        const rect = container.getBoundingClientRect()
        if (rect.width <= 0 || rect.height <= 0) return null
        const dx = (clientX - session.startClientX) / rect.width
        const dy = (clientY - session.startClientY) / rect.height
        return {
          x: clamp(session.startX + dx, 0, Math.max(0, 1 - session.width)),
          y: clamp(
            session.startY + dy,
            0,
            Math.max(0, 1 - session.heightFraction),
          ),
          width: session.width,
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

      return { x: nextX, y: nextY, width: nextWidth }
    }

    const handlePointerMove = (e: PointerEvent) => {
      const next = computeNext(e.clientX, e.clientY)
      if (!next) return
      setDraft(next)
      if (configRef.current.isDynamic) {
        onChangeRef.current?.({
          x: configRef.current.x,
          y: configRef.current.y,
          width: next.width,
        })
      }
    }

    const handlePointerUp = (e: PointerEvent) => {
      if (!dragSessionRef.current) return
      const next = computeNext(e.clientX, e.clientY)
      dragSessionRef.current = null
      setDraft(null)
      if (next) {
        if (configRef.current.isDynamic) {
          onChangeRef.current?.({
            x: configRef.current.x,
            y: configRef.current.y,
            width: next.width,
          })
        } else {
          onChangeRef.current?.(next)
        }
      }
    }

    const handleWindowBlur = () => {
      if (!dragSessionRef.current) return
      dragSessionRef.current = null
      setDraft(null)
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
    )
  const clampedStaticX = clamp(activeX, 0, Math.max(0, 1 - clampedWidth))
  const clampedStaticY = clamp(activeY, 0, Math.max(0, 1 - clampedHeight))

  const dynamicFrame = config.isDynamic
    ? evaluateWatermarkFrame(
        config,
        mediaElement?.currentTime ?? 0,
        clampedWidth,
        clampedHeight,
      )
    : null

  return (
    <div
      ref={containerRef}
      className="absolute inset-0 z-[15] overflow-hidden pointer-events-none"
    >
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
          visibility:
            dynamicFrame && !dynamicFrame.visible ? 'hidden' : 'visible',
        }}
        className={cn(
          'absolute',
          isEditMode && 'pointer-events-auto select-none',
          isEditMode &&
            !config.isDynamic &&
            'cursor-move outline-1 outline-dashed outline-primary',
          isEditMode &&
            config.isDynamic &&
            'outline-1 outline-dashed outline-primary',
        )}
      >
        <img
          ref={imgRef}
          src={previewSrc}
          alt=""
          draggable={false}
          onLoad={() => {
            measureGeometry()
            if (configRef.current.isDynamic) {
              applyDynamicAtTime(mediaElement?.currentTime ?? 0)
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
              className="absolute -top-1.5 -left-1.5 w-3 h-3 rounded-full bg-white border-2 border-primary shadow-sm cursor-nwse-resize"
            />
            <div
              onPointerDown={(e) => startResize('ne', e)}
              className="absolute -top-1.5 -right-1.5 w-3 h-3 rounded-full bg-white border-2 border-primary shadow-sm cursor-nesw-resize"
            />
            <div
              onPointerDown={(e) => startResize('sw', e)}
              className="absolute -bottom-1.5 -left-1.5 w-3 h-3 rounded-full bg-white border-2 border-primary shadow-sm cursor-nesw-resize"
            />
            <div
              onPointerDown={(e) => startResize('se', e)}
              className="absolute -bottom-1.5 -right-1.5 w-3 h-3 rounded-full bg-white border-2 border-primary shadow-sm cursor-nwse-resize"
            />
          </>
        ) : null}
      </div>
    </div>
  )
}

export default WatermarkOverlay
