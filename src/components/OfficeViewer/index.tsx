import {
  createTheme,
  createViewerController,
  DocViewer,
  useViewerState,
} from '@p10node/office-engine'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'

import Icon from '@/components/Icon'
import { isTextEntryElement } from '@/utils/keyboard'
import { cn } from '@/utils/tailwind'

const MIN_ZOOM = 0.5
const MAX_ZOOM = 2.5
const ZOOM_STEP = 0.25
const DEFAULT_VIEWER_WIDTH = 560
const MIN_VIEWER_WIDTH = 340

type OfficeViewerProps = {
  src: string
  fileName: string
  extension?: string | null
  className?: string
}

function OfficeViewer({
  src,
  fileName,
  extension,
  className,
}: OfficeViewerProps) {
  const controller = useMemo(() => createViewerController(), [])
  const viewerState = useViewerState(controller)
  const [errorSrc, setErrorSrc] = useState<string | null>(null)
  const hasError = errorSrc === src
  const viewerContainerRef = useRef<HTMLDivElement | null>(null)
  const hasUserResizedRef = useRef(false)
  const [viewerWidth, setViewerWidth] = useState(DEFAULT_VIEWER_WIDTH)
  const [pageInput, setPageInput] = useState('1')
  const [isEditingPage, setIsEditingPage] = useState(false)
  const [isDark, setIsDark] = useState(() =>
    document.documentElement.classList.contains('dark'),
  )

  useEffect(() => {
    const observer = new MutationObserver(() => {
      setIsDark(document.documentElement.classList.contains('dark'))
    })
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['class'],
    })
    return () => observer.disconnect()
  }, [])

  const viewerTheme = useMemo(
    () =>
      createTheme({
        mode: isDark ? 'dark' : 'light',
        tokens: { bg: 'transparent' },
      }),
    [isDark],
  )

  const currentPage = viewerState.page?.current ?? 1
  const pageCount = viewerState.page?.count ?? 0

  useEffect(() => {
    if (!isEditingPage) {
      setPageInput(String(currentPage))
    }
  }, [currentPage, isEditingPage])

  const isSpreadsheet =
    extension?.toLowerCase() === 'xlsx' ||
    extension?.toLowerCase() === 'csv' ||
    viewerState.kind === 'xlsx'

  // Auto-fit viewer width to available height (matching PdfViewer's exact sizing)
  useEffect(() => {
    const el = viewerContainerRef.current
    if (!el || isSpreadsheet || hasUserResizedRef.current) return
    const aspectRatio =
      extension?.toLowerCase() === 'pptx' || viewerState.kind === 'pptx'
        ? 16 / 9
        : 8.5 / 11
    const fitWidthToHeight = () => {
      if (hasUserResizedRef.current) return
      const availableHeight = Math.max(280, el.clientHeight - 32)
      const parentMax = el.parentElement?.parentElement?.clientWidth ?? 1200
      const idealWidth = Math.round(availableHeight * aspectRatio + 32)
      setViewerWidth(
        Math.max(MIN_VIEWER_WIDTH, Math.min(parentMax, idealWidth)),
      )
    }
    fitWidthToHeight()
    const observer = new ResizeObserver(fitWidthToHeight)
    observer.observe(el)
    return () => observer.disconnect()
  }, [extension, isSpreadsheet, viewerState.kind])

  const handleResizePointerDown = useCallback(
    (side: 'left' | 'right') => (evt: React.PointerEvent<HTMLDivElement>) => {
      evt.preventDefault()
      hasUserResizedRef.current = true
      const startX = evt.clientX
      const startWidth = viewerWidth
      const maxWidth = Math.max(MIN_VIEWER_WIDTH, window.innerWidth - 420)

      const onPointerMove = (moveEvt: PointerEvent) => {
        const delta = (moveEvt.clientX - startX) * (side === 'right' ? 2 : -2)
        const next = Math.max(
          MIN_VIEWER_WIDTH,
          Math.min(maxWidth, Math.round(startWidth + delta)),
        )
        setViewerWidth(next)
      }

      const onPointerUp = () => {
        window.removeEventListener('pointermove', onPointerMove)
        window.removeEventListener('pointerup', onPointerUp)
      }

      window.addEventListener('pointermove', onPointerMove)
      window.addEventListener('pointerup', onPointerUp)
    },
    [viewerWidth],
  )

  const goToPage = useCallback(
    (target: number) => {
      if (pageCount <= 0) return
      const clamped = Math.max(1, Math.min(pageCount, target))
      setPageInput(String(clamped))
      if (
        viewerState.outline?.kind === 'slides' &&
        viewerState.outline.items[clamped - 1]
      ) {
        controller.goto(viewerState.outline.items[clamped - 1].id)
      } else {
        controller.gotoPage(clamped)
      }
    },
    [controller, pageCount, viewerState.outline],
  )

  const commitPageInput = useCallback(() => {
    setIsEditingPage(false)
    const parsed = Number.parseInt(pageInput.trim(), 10)
    if (Number.isFinite(parsed)) {
      goToPage(parsed)
    } else {
      setPageInput(String(currentPage))
    }
  }, [pageInput, currentPage, goToPage])

  const effectiveZoom = viewerState.zoom?.effective ?? 1

  const handleZoomOut = useCallback(() => {
    const next = Math.max(
      MIN_ZOOM,
      Math.round((effectiveZoom - ZOOM_STEP) * 100) / 100,
    )
    controller.setZoom(next)
  }, [controller, effectiveZoom])

  const handleZoomIn = useCallback(() => {
    const next = Math.min(
      MAX_ZOOM,
      Math.round((effectiveZoom + ZOOM_STEP) * 100) / 100,
    )
    controller.setZoom(next)
  }, [controller, effectiveZoom])

  const handleZoomReset = useCallback(() => {
    controller.setZoom('fit')
  }, [controller])

  // Keyboard navigation (Left/Right arrows for pages, Cmd/Ctrl +/-/0 for zoom)
  useEffect(() => {
    const handleKeyDown = (evt: KeyboardEvent) => {
      if (isTextEntryElement(document.activeElement as HTMLElement | null))
        return
      if (evt.metaKey || evt.ctrlKey) {
        if (evt.key === '=' || evt.key === '+') {
          evt.preventDefault()
          handleZoomIn()
        } else if (evt.key === '-') {
          evt.preventDefault()
          handleZoomOut()
        } else if (evt.key === '0') {
          evt.preventDefault()
          handleZoomReset()
        }
        return
      }
      if (pageCount > 0) {
        if (evt.key === 'ArrowRight') {
          evt.preventDefault()
          goToPage(currentPage + 1)
        } else if (evt.key === 'ArrowLeft') {
          evt.preventDefault()
          goToPage(currentPage - 1)
        }
      }
    }
    window.addEventListener('keydown', handleKeyDown)
    return () => window.removeEventListener('keydown', handleKeyDown)
  }, [
    currentPage,
    pageCount,
    goToPage,
    handleZoomIn,
    handleZoomOut,
    handleZoomReset,
  ])

  // Trackpad pinch & Cmd/Ctrl + mouse wheel zoom
  useEffect(() => {
    const container = viewerContainerRef.current
    if (!container) return
    const handleWheel = (evt: WheelEvent) => {
      if (!evt.ctrlKey && !evt.metaKey) return
      evt.preventDefault()
      const delta = -evt.deltaY * 0.005
      const next = Math.max(
        MIN_ZOOM,
        Math.min(MAX_ZOOM, Math.round((effectiveZoom + delta) * 100) / 100),
      )
      controller.setZoom(next)
    }
    container.addEventListener('wheel', handleWheel, { passive: false })
    return () => container.removeEventListener('wheel', handleWheel)
  }, [controller, effectiveZoom])

  if (hasError) {
    return (
      <div className="flex flex-col items-center justify-center gap-3 w-[260px] h-[340px] mx-auto rounded-3xl border-1 border-zinc-200 dark:border-zinc-800 bg-zinc-100/80 dark:bg-zinc-900/70">
        <Icon name="document" size={104} className="text-primary" />
        {extension ? (
          <span className="px-3 py-1 rounded-full text-xs font-semibold tracking-wide bg-primary/15 text-primary">
            {extension.toUpperCase()}
          </span>
        ) : null}
      </div>
    )
  }

  const zoomPct = Math.round(effectiveZoom * 100)
  const showControls =
    !viewerState.loading && (viewerState.zoom != null || pageCount > 0)

  return (
    <div
      className={cn(
        'relative flex flex-col items-center w-full mt-8',
        className,
      )}
    >
      <div
        className={cn('relative max-w-full', isSpreadsheet && 'w-full')}
        style={isSpreadsheet ? undefined : { width: `${viewerWidth}px` }}
      >
        {!isSpreadsheet ? (
          <>
            <div
              onPointerDown={handleResizePointerDown('left')}
              className="group absolute top-4 bottom-4 -left-2 z-10 w-3 cursor-ew-resize flex items-center justify-center"
            >
              <div className="h-10 w-1 rounded-full bg-zinc-400/0 group-hover:bg-zinc-400/70 dark:group-hover:bg-zinc-500/70 transition-colors" />
            </div>
            <div
              onPointerDown={handleResizePointerDown('right')}
              className="group absolute top-4 bottom-4 -right-2 z-10 w-3 cursor-ew-resize flex items-center justify-center"
            >
              <div className="h-10 w-1 rounded-full bg-zinc-400/0 group-hover:bg-zinc-400/70 dark:group-hover:bg-zinc-500/70 transition-colors" />
            </div>
          </>
        ) : null}
        <div
          ref={viewerContainerRef}
          className="relative w-full h-[calc(100vh-350px)] rounded-3xl border-1 border-zinc-200 dark:border-zinc-800 bg-zinc-100/80 dark:bg-zinc-900/70 overflow-hidden [&_*::-webkit-scrollbar]:w-[6px] [&_*::-webkit-scrollbar]:h-[6px] [&_*::-webkit-scrollbar-track]:bg-transparent [&_*::-webkit-scrollbar-thumb]:rounded-full [&_*::-webkit-scrollbar-thumb]:bg-zinc-400/45 [&_*::-webkit-scrollbar-thumb]:border-2 [&_*::-webkit-scrollbar-thumb]:border-solid [&_*::-webkit-scrollbar-thumb]:border-transparent [&_*::-webkit-scrollbar-thumb]:bg-clip-padding [&_*::-webkit-scrollbar-thumb:hover]:border-0 [&_*::-webkit-scrollbar-thumb:hover]:bg-zinc-400/80 [&_*::-webkit-scrollbar-thumb:active]:border-0 [&_*::-webkit-scrollbar-thumb:active]:bg-zinc-500 dark:[&_*::-webkit-scrollbar-thumb]:bg-zinc-400/55 dark:[&_*::-webkit-scrollbar-thumb:hover]:bg-zinc-300/80 dark:[&_*::-webkit-scrollbar-thumb:active]:bg-zinc-200"
        >
          <DocViewer
            src={src}
            name={fileName}
            zoom="fit"
            theme={viewerTheme}
            headless
            controller={controller}
            allowEdit={false}
            allowSave={false}
            allowDownload={false}
            fileMenu={false}
            allowOpen={false}
            captureSelectAll={false}
            comments={false}
            worker={false}
            onError={() => setErrorSrc(src)}
            style={{ width: '100%', height: '100%' }}
          />
        </div>
      </div>

      {showControls ? (
        <div className="mt-2 inline-flex items-center gap-1.5 rounded-full bg-white/95 dark:bg-zinc-900/95 backdrop-blur-md border border-zinc-200 dark:border-zinc-800 shadow-sm px-2.5 py-1 text-xs text-zinc-700 dark:text-zinc-200">
          {pageCount > 0 ? (
            <>
              <button
                type="button"
                onClick={() => goToPage(currentPage - 1)}
                disabled={currentPage <= 1}
                className="w-5 h-5 rounded-full flex items-center justify-center hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-35 transition-colors"
                aria-label="Previous page"
              >
                <Icon name="chevron" size={14} className="rotate-90" />
              </button>
              <div className="inline-flex items-center gap-1 tabular-nums">
                <input
                  type="text"
                  inputMode="numeric"
                  value={pageInput}
                  onFocus={() => setIsEditingPage(true)}
                  onChange={(evt) => setPageInput(evt.target.value)}
                  onBlur={commitPageInput}
                  onKeyDown={(evt) => {
                    if (evt.key === 'Enter') {
                      evt.preventDefault()
                      commitPageInput()
                      evt.currentTarget.blur()
                    }
                  }}
                  className="w-7 text-center bg-transparent rounded hover:bg-zinc-100 dark:hover:bg-zinc-800 focus:bg-zinc-100 dark:focus:bg-zinc-800 outline-none text-xs tabular-nums"
                  aria-label="Current page"
                />
                <span className="text-zinc-400 dark:text-zinc-500">/</span>
                <span className="text-zinc-600 dark:text-zinc-300">
                  {pageCount}
                </span>
              </div>
              <button
                type="button"
                onClick={() => goToPage(currentPage + 1)}
                disabled={currentPage >= pageCount}
                className="w-5 h-5 rounded-full flex items-center justify-center hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-35 transition-colors"
                aria-label="Next page"
              >
                <Icon name="chevron" size={14} className="-rotate-90" />
              </button>
              {viewerState.zoom ? (
                <span className="h-3.5 w-px bg-zinc-200 dark:bg-zinc-700 mx-0.5" />
              ) : null}
            </>
          ) : null}
          {viewerState.zoom ? (
            <div className="inline-flex items-center gap-1">
              <button
                type="button"
                onClick={handleZoomOut}
                disabled={effectiveZoom <= MIN_ZOOM}
                className="w-5 h-5 rounded-full flex items-center justify-center hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-35 transition-colors"
                aria-label="Zoom out"
              >
                −
              </button>
              <button
                type="button"
                onClick={handleZoomReset}
                className="min-w-[40px] px-1 text-center tabular-nums hover:text-primary transition-colors"
              >
                {zoomPct}%
              </button>
              <button
                type="button"
                onClick={handleZoomIn}
                disabled={effectiveZoom >= MAX_ZOOM}
                className="w-5 h-5 rounded-full flex items-center justify-center hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-35 transition-colors"
                aria-label="Zoom in"
              >
                +
              </button>
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  )
}

export default OfficeViewer
