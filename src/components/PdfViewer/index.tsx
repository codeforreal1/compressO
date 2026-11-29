import { GlobalWorkerOptions, getDocument } from 'pdfjs-dist'
import pdfWorkerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url'
import type {
  PDFDocumentProxy,
  RenderTask,
} from 'pdfjs-dist/types/src/display/api'
import { useCallback, useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

import Icon from '@/components/Icon'
import Image from '@/components/Image'
import Spinner from '@/components/Spinner'
import Tooltip from '@/components/Tooltip'
import { isTextEntryElement } from '@/utils/keyboard'
import { cn } from '@/utils/tailwind'

GlobalWorkerOptions.workerSrc = pdfWorkerUrl

const MIN_ZOOM = 0.5
const MAX_ZOOM = 2.5
const ZOOM_STEP = 0.25
const DEFAULT_VIEWER_WIDTH = 560
const MIN_VIEWER_WIDTH = 340

type PdfPageProps = {
  doc: PDFDocumentProxy
  pageNumber: number
  targetWidth: number
  aspectRatio: number
  extraRotation?: number
  scrollRoot: HTMLDivElement | null
  onBecomeVisible: (pageNumber: number) => void
  registerRef: (pageNumber: number, el: HTMLDivElement | null) => void
}

function PdfPageCanvas({
  doc,
  pageNumber,
  targetWidth,
  aspectRatio,
  extraRotation = 0,
  scrollRoot,
  onBecomeVisible,
  registerRef,
}: PdfPageProps) {
  const wrapperRef = useRef<HTMLDivElement | null>(null)
  const canvasRef = useRef<HTMLCanvasElement | null>(null)
  const renderTaskRef = useRef<RenderTask | null>(null)
  const [isNearViewport, setIsNearViewport] = useState(pageNumber <= 2)
  const [pageHeight, setPageHeight] = useState(() =>
    Math.round(targetWidth / aspectRatio),
  )

  // Observe proximity to viewport (render only nearby pages so 500-page PDFs stay fast)
  useEffect(() => {
    const el = wrapperRef.current
    if (!el || !scrollRoot) return

    const nearObserver = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          setIsNearViewport(entry.isIntersecting)
        }
      },
      { root: scrollRoot, rootMargin: '600px 0px' },
    )
    nearObserver.observe(el)

    const activeObserver = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting && entry.intersectionRatio >= 0.4) {
            onBecomeVisible(pageNumber)
          }
        }
      },
      { root: scrollRoot, threshold: [0.4, 0.7] },
    )
    activeObserver.observe(el)

    return () => {
      nearObserver.disconnect()
      activeObserver.disconnect()
    }
  }, [scrollRoot, pageNumber, onBecomeVisible])

  // Render page canvas when near viewport or when width/zoom changes
  useEffect(() => {
    if (!isNearViewport || targetWidth <= 0) return
    const canvas = canvasRef.current
    if (!canvas) return

    let cancelled = false
    renderTaskRef.current?.cancel()
    renderTaskRef.current = null

    doc
      .getPage(pageNumber)
      .then((page) => {
        if (cancelled) return
        const totalRotation =
          ((((page.rotate ?? 0) + extraRotation) % 360) + 360) % 360
        const unscaled = page.getViewport({ scale: 1, rotation: totalRotation })
        const cssScale = targetWidth / unscaled.width
        const cssHeight = Math.round(unscaled.height * cssScale)
        setPageHeight(cssHeight)

        const dpr = Math.min(window.devicePixelRatio || 1, 2)
        const viewport = page.getViewport({
          scale: cssScale * dpr,
          rotation: totalRotation,
        })

        canvas.width = Math.floor(viewport.width)
        canvas.height = Math.floor(viewport.height)
        canvas.style.width = `${Math.floor(targetWidth)}px`
        canvas.style.height = `${cssHeight}px`

        const context = canvas.getContext('2d')
        if (!context) return

        const renderTask = page.render({
          canvas,
          canvasContext: context,
          viewport,
        })
        renderTaskRef.current = renderTask
        return renderTask.promise
      })
      .catch((err) => {
        if (cancelled || err?.name === 'RenderingCancelledException') return
      })

    return () => {
      cancelled = true
      renderTaskRef.current?.cancel()
      renderTaskRef.current = null
    }
  }, [doc, pageNumber, targetWidth, isNearViewport, extraRotation])

  useEffect(() => {
    setPageHeight(Math.round(targetWidth / aspectRatio))
  }, [targetWidth, aspectRatio])

  return (
    <div
      ref={(el) => {
        wrapperRef.current = el
        registerRef(pageNumber, el)
      }}
      style={{
        width: `${Math.floor(targetWidth)}px`,
        minHeight: `${pageHeight}px`,
      }}
      className="mx-auto flex-shrink-0 rounded-xl shadow-md bg-white overflow-hidden"
    >
      {isNearViewport ? <canvas ref={canvasRef} className="block" /> : null}
    </div>
  )
}

type PdfViewerProps = {
  src: string
  fallbackThumbnailSrc?: string | null
  initialPageCount?: number | null
  pageRotations?: Record<number, number>
  jumpToPageRequest?: { page: number; seq: number } | null
  onPageChange?: (page: number) => void
  className?: string
}

function PdfViewer({
  src,
  fallbackThumbnailSrc,
  initialPageCount,
  pageRotations,
  jumpToPageRequest,
  onPageChange,
  className,
}: PdfViewerProps) {
  const { t } = useTranslation()
  const scrollContainerRef = useRef<HTMLDivElement | null>(null)
  const pageRefs = useRef<Map<number, HTMLDivElement>>(new Map())

  const [pdfDoc, setPdfDoc] = useState<PDFDocumentProxy | null>(null)
  const [numPages, setNumPages] = useState<number>(initialPageCount ?? 0)
  const [currentPage, setCurrentPage] = useState(1)
  const [pageInput, setPageInput] = useState('1')
  const [isEditingPage, setIsEditingPage] = useState(false)
  const [zoom, setZoom] = useState(1)
  const [viewerWidth, setViewerWidth] = useState(DEFAULT_VIEWER_WIDTH)
  const hasUserResizedRef = useRef(false)
  const [containerWidth, setContainerWidth] = useState(DEFAULT_VIEWER_WIDTH)
  const [aspectRatio, setAspectRatio] = useState(8.5 / 11)
  const [isLoadingDoc, setIsLoadingDoc] = useState(true)
  const [hasError, setHasError] = useState(false)

  // Measure available container width dynamically
  useEffect(() => {
    const el = scrollContainerRef.current
    if (!el) return
    const update = () => {
      const next = Math.max(280, el.clientWidth - 32)
      setContainerWidth(next)
    }
    update()
    const observer = new ResizeObserver(update)
    observer.observe(el)
    return () => observer.disconnect()
  }, [])

  // Fit default viewer width to show one full page vertically (until the user manually resizes)
  useEffect(() => {
    const el = scrollContainerRef.current
    if (!el || hasUserResizedRef.current) return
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
  }, [aspectRatio])

  const handleResizePointerDown = useCallback(
    (side: 'left' | 'right') => (evt: React.PointerEvent<HTMLDivElement>) => {
      evt.preventDefault()
      hasUserResizedRef.current = true
      const startX = evt.clientX
      const startWidth = viewerWidth
      const parentMax =
        scrollContainerRef.current?.parentElement?.parentElement?.clientWidth ??
        1200

      const handleMove = (moveEvt: PointerEvent) => {
        const delta =
          side === 'right'
            ? (moveEvt.clientX - startX) * 2
            : (startX - moveEvt.clientX) * 2
        const next = Math.round(
          Math.max(MIN_VIEWER_WIDTH, Math.min(parentMax, startWidth + delta)),
        )
        setViewerWidth(next)
      }

      const handleUp = () => {
        window.removeEventListener('pointermove', handleMove)
        window.removeEventListener('pointerup', handleUp)
      }

      window.addEventListener('pointermove', handleMove)
      window.addEventListener('pointerup', handleUp)
    },
    [viewerWidth],
  )

  // Load PDF document when `src` changes
  useEffect(() => {
    let cancelled = false
    setIsLoadingDoc(true)
    setHasError(false)
    setCurrentPage(1)
    setZoom(1)
    setPdfDoc(null)

    const loadingTask = getDocument({
      url: src,
      useSystemFonts: true,
    })

    loadingTask.promise
      .then(async (doc) => {
        if (cancelled) {
          loadingTask.destroy().catch(() => {})
          return
        }
        try {
          const firstPage = await doc.getPage(1)
          const vp = firstPage.getViewport({ scale: 1 })
          if (!cancelled && vp.width > 0 && vp.height > 0) {
            setAspectRatio(vp.width / vp.height)
          }
        } catch {
          // keep default aspect ratio
        }
        if (cancelled) return
        setPdfDoc(doc)
        setNumPages(doc.numPages)
        setIsLoadingDoc(false)
      })
      .catch(() => {
        if (cancelled) return
        setHasError(true)
        setIsLoadingDoc(false)
      })

    return () => {
      cancelled = true
      loadingTask.destroy().catch(() => {})
      setPdfDoc(null)
    }
  }, [src])

  const registerPageRef = useCallback(
    (pageNumber: number, el: HTMLDivElement | null) => {
      if (el) {
        pageRefs.current.set(pageNumber, el)
      } else {
        pageRefs.current.delete(pageNumber)
      }
    },
    [],
  )

  const scrollToPage = useCallback(
    (target: number) => {
      const clamped = Math.max(1, Math.min(numPages, target))
      setCurrentPage(clamped)
      setPageInput(String(clamped))
      const el = pageRefs.current.get(clamped)
      el?.scrollIntoView({ behavior: 'smooth', block: 'start' })
    },
    [numPages],
  )

  useEffect(() => {
    if (!jumpToPageRequest || numPages <= 0) return
    scrollToPage(jumpToPageRequest.page)
  }, [jumpToPageRequest, numPages, scrollToPage])

  useEffect(() => {
    if (!isEditingPage) {
      setPageInput(String(currentPage))
    }
    onPageChange?.(currentPage)
  }, [currentPage, isEditingPage, onPageChange])

  const commitPageInput = useCallback(() => {
    setIsEditingPage(false)
    const parsed = Number.parseInt(pageInput.trim(), 10)
    if (Number.isFinite(parsed)) {
      scrollToPage(parsed)
    } else {
      setPageInput(String(currentPage))
    }
  }, [pageInput, currentPage, scrollToPage])

  // Keyboard navigation (Left/Right arrows for pages, Cmd/Ctrl +/-/0 for zoom)
  useEffect(() => {
    const handleKeyDown = (evt: KeyboardEvent) => {
      if (isTextEntryElement(evt.target as HTMLElement | null)) {
        return
      }
      if ((evt.metaKey || evt.ctrlKey) && !evt.altKey) {
        if (
          evt.key === '=' ||
          evt.key === '+' ||
          evt.code === 'Equal' ||
          evt.code === 'NumpadAdd'
        ) {
          evt.preventDefault()
          evt.stopPropagation()
          setZoom((z) =>
            Math.min(MAX_ZOOM, Math.round((z + ZOOM_STEP) * 100) / 100),
          )
        } else if (
          evt.key === '-' ||
          evt.key === '_' ||
          evt.code === 'Minus' ||
          evt.code === 'NumpadSubtract'
        ) {
          evt.preventDefault()
          evt.stopPropagation()
          setZoom((z) =>
            Math.max(MIN_ZOOM, Math.round((z - ZOOM_STEP) * 100) / 100),
          )
        } else if (
          evt.key === '0' ||
          evt.code === 'Digit0' ||
          evt.code === 'Numpad0'
        ) {
          evt.preventDefault()
          evt.stopPropagation()
          setZoom(1)
        }
        return
      }
      if (numPages <= 1 || evt.metaKey || evt.ctrlKey || evt.altKey) {
        return
      }
      if (evt.key === 'ArrowLeft') {
        evt.preventDefault()
        scrollToPage(currentPage - 1)
      } else if (evt.key === 'ArrowRight') {
        evt.preventDefault()
        scrollToPage(currentPage + 1)
      }
    }
    window.addEventListener('keydown', handleKeyDown, true)
    return () => window.removeEventListener('keydown', handleKeyDown, true)
  }, [numPages, currentPage, scrollToPage])

  // Cmd/Ctrl + mouse wheel (and trackpad pinch) to zoom in/out
  useEffect(() => {
    const el = scrollContainerRef.current
    if (!el) return
    const handleWheel = (evt: WheelEvent) => {
      if (!(evt.metaKey || evt.ctrlKey)) return
      evt.preventDefault()
      const direction = evt.deltaY < 0 ? 1 : -1
      const step = Math.abs(evt.deltaY) < 12 ? 0.08 : ZOOM_STEP
      setZoom((z) =>
        Math.max(
          MIN_ZOOM,
          Math.min(MAX_ZOOM, Math.round((z + direction * step) * 100) / 100),
        ),
      )
    }
    el.addEventListener('wheel', handleWheel, { passive: false })
    return () => el.removeEventListener('wheel', handleWheel)
  }, [])

  if (hasError) {
    return fallbackThumbnailSrc ? (
      <Image
        alt={t('preview.mediaToCompress')}
        src={fallbackThumbnailSrc}
        className="object-contain rounded-3xl max-h-[60vh] border-1 border-zinc-200 dark:border-zinc-900 min-w-[100px] min-h-[100px]"
      />
    ) : (
      <div className="flex items-center justify-center w-[260px] h-[340px] rounded-3xl border-1 border-zinc-200 dark:border-zinc-900 bg-zinc-100 dark:bg-zinc-900">
        <Icon name="document" size={120} className="text-primary" />
      </div>
    )
  }

  const pageWidth = Math.max(240, containerWidth * zoom)

  return (
    <div
      className={cn(
        'relative flex flex-col items-center w-full mt-8',
        className,
      )}
    >
      <div
        className="relative max-w-full"
        style={{ width: `${viewerWidth}px` }}
      >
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
        <div
          ref={scrollContainerRef}
          className="relative w-full h-[calc(100vh-350px)] overflow-auto [&::-webkit-scrollbar]:w-[6px] [&::-webkit-scrollbar]:h-[6px] [&::-webkit-scrollbar-track]:bg-transparent [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-zinc-400/45 [&::-webkit-scrollbar-thumb]:border-2 [&::-webkit-scrollbar-thumb]:border-solid [&::-webkit-scrollbar-thumb]:border-transparent [&::-webkit-scrollbar-thumb]:bg-clip-padding [&::-webkit-scrollbar-thumb:hover]:border-0 [&::-webkit-scrollbar-thumb:hover]:bg-zinc-400/80 [&::-webkit-scrollbar-thumb:active]:border-0 [&::-webkit-scrollbar-thumb:active]:bg-zinc-500 dark:[&::-webkit-scrollbar-thumb]:bg-zinc-400/55 dark:[&::-webkit-scrollbar-thumb:hover]:bg-zinc-300/80 dark:[&::-webkit-scrollbar-thumb:active]:bg-zinc-200 rounded-3xl border-1 border-zinc-200 dark:border-zinc-800 bg-zinc-100/80 dark:bg-zinc-900/70 p-4"
        >
          {isLoadingDoc || !pdfDoc ? (
            <div className="flex items-center justify-center w-full h-full">
              <Spinner />
            </div>
          ) : (
            <div className="flex flex-col gap-4 items-center w-full min-w-fit">
              {Array.from({ length: numPages }, (_, idx) => {
                const pageNum = idx + 1
                return (
                  <PdfPageCanvas
                    key={`${src}-${pageNum}`}
                    doc={pdfDoc}
                    pageNumber={pageNum}
                    targetWidth={pageWidth}
                    aspectRatio={aspectRatio}
                    extraRotation={pageRotations?.[pageNum] ?? 0}
                    scrollRoot={scrollContainerRef.current}
                    onBecomeVisible={setCurrentPage}
                    registerRef={registerPageRef}
                  />
                )
              })}
            </div>
          )}
        </div>
      </div>

      {!isLoadingDoc && numPages > 0 ? (
        <div className="mt-2.5 flex items-center gap-2 rounded-full border border-zinc-200/80 dark:border-zinc-800 bg-white/80 dark:bg-zinc-900/80 backdrop-blur-md px-3 py-1 text-xs text-zinc-700 dark:text-zinc-300 shadow-sm">
          {numPages > 1 ? (
            <>
              <Tooltip content={t('pdfViewer.previousPage')}>
                <button
                  type="button"
                  aria-label={t('pdfViewer.previousPage')}
                  disabled={currentPage <= 1}
                  onClick={() => scrollToPage(currentPage - 1)}
                  className="p-1 rounded-full hover:bg-zinc-200/70 dark:hover:bg-zinc-800 disabled:opacity-35 disabled:pointer-events-none transition-colors"
                >
                  <Icon name="chevron" size={14} className="rotate-90" />
                </button>
              </Tooltip>
              <div className="flex items-center gap-1 tabular-nums font-medium">
                <input
                  type="text"
                  inputMode="numeric"
                  aria-label={t('pdfViewer.pageOf', {
                    current: currentPage,
                    total: numPages,
                  })}
                  value={pageInput}
                  onFocus={(evt) => {
                    setIsEditingPage(true)
                    evt.currentTarget.select()
                  }}
                  onChange={(evt) => {
                    const digitsOnly = evt.target.value.replace(/[^0-9]/g, '')
                    setPageInput(digitsOnly)
                  }}
                  onBlur={commitPageInput}
                  onKeyDown={(evt) => {
                    if (evt.key === 'Enter') {
                      evt.preventDefault()
                      evt.currentTarget.blur()
                    } else if (evt.key === 'Escape') {
                      evt.preventDefault()
                      setIsEditingPage(false)
                      setPageInput(String(currentPage))
                      evt.currentTarget.blur()
                    }
                  }}
                  style={{
                    width: `${Math.max(2, String(numPages).length) + 1}ch`,
                  }}
                  className="bg-transparent text-center rounded px-0.5 py-0.5 outline-none hover:bg-zinc-200/70 dark:hover:bg-zinc-800 focus:bg-zinc-200/80 dark:focus:bg-zinc-800 focus:ring-1 focus:ring-primary transition-colors"
                />
                <span className="text-zinc-400 dark:text-zinc-500">/</span>
                <span>{numPages}</span>
              </div>
              <Tooltip content={t('pdfViewer.nextPage')}>
                <button
                  type="button"
                  aria-label={t('pdfViewer.nextPage')}
                  disabled={currentPage >= numPages}
                  onClick={() => scrollToPage(currentPage + 1)}
                  className="p-1 rounded-full hover:bg-zinc-200/70 dark:hover:bg-zinc-800 disabled:opacity-35 disabled:pointer-events-none transition-colors"
                >
                  <Icon name="chevron" size={14} className="-rotate-90" />
                </button>
              </Tooltip>
              <div className="w-px h-3.5 bg-zinc-300 dark:bg-zinc-700 mx-0.5" />
            </>
          ) : null}
          <Tooltip content={t('pdfViewer.zoomOut')}>
            <button
              type="button"
              aria-label={t('pdfViewer.zoomOut')}
              disabled={zoom <= MIN_ZOOM}
              onClick={() =>
                setZoom((z) =>
                  Math.max(MIN_ZOOM, Math.round((z - ZOOM_STEP) * 100) / 100),
                )
              }
              className="px-1.5 py-0.5 rounded-full hover:bg-zinc-200/70 dark:hover:bg-zinc-800 disabled:opacity-35 disabled:pointer-events-none transition-colors font-semibold"
            >
              −
            </button>
          </Tooltip>
          <Tooltip content={t('pdfViewer.resetZoom')}>
            <button
              type="button"
              aria-label={t('pdfViewer.resetZoom')}
              onClick={() => setZoom(1)}
              className="tabular-nums min-w-[40px] text-center hover:text-primary transition-colors"
            >
              {Math.round(zoom * 100)}%
            </button>
          </Tooltip>
          <Tooltip content={t('pdfViewer.zoomIn')}>
            <button
              type="button"
              aria-label={t('pdfViewer.zoomIn')}
              disabled={zoom >= MAX_ZOOM}
              onClick={() =>
                setZoom((z) =>
                  Math.min(MAX_ZOOM, Math.round((z + ZOOM_STEP) * 100) / 100),
                )
              }
              className="px-1.5 py-0.5 rounded-full hover:bg-zinc-200/70 dark:hover:bg-zinc-800 disabled:opacity-35 disabled:pointer-events-none transition-colors font-semibold"
            >
              +
            </button>
          </Tooltip>
        </div>
      ) : null}
    </div>
  )
}

export default PdfViewer
