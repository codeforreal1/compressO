import { Divider } from '@heroui/react'
import { AnimatePresence, motion } from 'framer-motion'
import { useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

import Button from '@/components/Button'
import Card from '@/components/Card'
import Icon from '@/components/Icon'
import InfoTooltip from '@/components/InfoTooltip'
import ScrollShadow from '@/components/ScrollShadow'
import Switch from '@/components/Switch'
import TextInput from '@/components/TextInput'
import Tooltip from '@/components/Tooltip'
import { appProxy } from '@/routes/(root)/-state'
import { isDocumentImageExtension, isPdfExtension } from '@/types/compression'
import { slideDownTransition } from '@/utils/animation'
import { glassEdge } from '@/utils/glass'
import { cn } from '@/utils/tailwind'
import { useDocumentConfig } from '../-useDocumentConfig'

type PageSelectionProps = {
  mediaIndex: number
}

function makeAllPages(pageCount: number): number[] {
  return Array.from({ length: pageCount }, (_, i) => i + 1)
}

function normalizeRotation(deg: number): number {
  return ((deg % 360) + 360) % 360
}

function formatPageRanges(pages: number[]): string {
  if (pages.length === 0) return ''
  const sorted = [...new Set(pages)].sort((a, b) => a - b)
  const parts: string[] = []
  let start = sorted[0]
  let end = sorted[0]
  for (let i = 1; i < sorted.length; i++) {
    if (sorted[i] === end + 1) {
      end = sorted[i]
    } else {
      parts.push(start === end ? `${start}` : `${start}-${end}`)
      start = sorted[i]
      end = sorted[i]
    }
  }
  parts.push(start === end ? `${start}` : `${start}-${end}`)
  return parts.join(', ')
}

function parsePageRanges(input: string, maxPage: number): number[] | null {
  const trimmed = input.trim()
  if (!trimmed) return []
  const result = new Set<number>()
  for (const rawPart of trimmed.split(',')) {
    const part = rawPart.trim()
    if (!part) continue
    const rangeMatch = part.match(/^(\d*)\s*-\s*(\d*)$/)
    if (rangeMatch) {
      const start = rangeMatch[1] ? Number.parseInt(rangeMatch[1], 10) : 1
      const end = rangeMatch[2] ? Number.parseInt(rangeMatch[2], 10) : maxPage
      if (Number.isNaN(start) || Number.isNaN(end) || start < 1 || end < 1) {
        return null
      }
      const lo = Math.max(1, Math.min(start, end))
      const hi = Math.min(maxPage, Math.max(start, end))
      for (let p = lo; p <= hi; p++) {
        result.add(p)
      }
      continue
    }
    if (/^\d+$/.test(part)) {
      const page = Number.parseInt(part, 10)
      if (page >= 1 && page <= maxPage) {
        result.add(page)
      }
      continue
    }
    return null
  }
  return [...result].sort((a, b) => a - b)
}

function PageSelection({ mediaIndex }: PageSelectionProps) {
  const { t } = useTranslation()
  const {
    documentItem,
    config,
    shouldDisableInput,
    updateConfig,
    isMergeBatch,
  } = useDocumentConfig(mediaIndex)

  const pageCount = documentItem?.documentInfoRaw?.pageCount ?? 0
  const rawPreviewPage = documentItem?.currentPreviewPage ?? 1
  const anchorPageRef = useRef<number | null>(null)
  const tileRefs = useRef<Map<number, HTMLButtonElement>>(new Map())
  const [draggedPage, setDraggedPage] = useState<number | null>(null)
  const [dragOver, setDragOver] = useState<{
    pageNum: number
    side: 'before' | 'after'
  } | null>(null)
  const dragStateRef = useRef<{
    pageNum: number
    startX: number
    startY: number
    isDragging: boolean
    over: { pageNum: number; side: 'before' | 'after' } | null
  } | null>(null)
  const suppressNextClickRef = useRef(false)

  const displayOrder = useMemo(
    () =>
      config.pageOrder && config.pageOrder.length === pageCount
        ? config.pageOrder
        : makeAllPages(pageCount),
    [config.pageOrder, pageCount],
  )

  const sortedSelectedPages = useMemo(() => {
    if (!config.shouldSelectPages) return null
    const list = config.selectedPages ?? makeAllPages(pageCount)
    return [...list].sort((a, b) => a - b)
  }, [config.shouldSelectPages, config.selectedPages, pageCount])

  const selectedSet = useMemo(
    () => new Set(sortedSelectedPages ?? []),
    [sortedSelectedPages],
  )

  const orderedSelectedPages = useMemo(
    () =>
      config.shouldSelectPages
        ? displayOrder.filter((p) => selectedSet.has(p))
        : null,
    [config.shouldSelectPages, displayOrder, selectedSet],
  )

  const formattedRanges = useMemo(
    () => formatPageRanges(sortedSelectedPages ?? []),
    [sortedSelectedPages],
  )
  const [rangeText, setRangeText] = useState(formattedRanges)
  const isEditingRangeRef = useRef(false)

  useEffect(() => {
    if (!isEditingRangeRef.current) {
      setRangeText(formattedRanges)
    }
  }, [formattedRanges])

  const commitRangeInput = (value: string) => {
    const parsed = parsePageRanges(value, pageCount)
    if (parsed === null) {
      setRangeText(formattedRanges)
      return
    }
    anchorPageRef.current = null
    updateConfig((draft) => {
      draft.selectedPages = parsed
    })
    setRangeText(formatPageRanges(parsed))
  }

  // After compression, PdfViewer displays the compressed PDF whose 1-based page k
  // corresponds to orderedSelectedPages[k - 1] in the original document.
  const currentPreviewPage =
    documentItem?.compressedFile?.isSuccessful &&
    orderedSelectedPages &&
    orderedSelectedPages.length > 0
      ? (orderedSelectedPages[rawPreviewPage - 1] ?? rawPreviewPage)
      : rawPreviewPage

  // Sync the right-side grid scroll position with the currently viewed page in PdfViewer
  useEffect(() => {
    if (!config.shouldSelectPages || pageCount <= 1) return
    const tile = tileRefs.current.get(currentPreviewPage)
    tile?.scrollIntoView({ behavior: 'smooth', block: 'nearest' })
  }, [currentPreviewPage, config.shouldSelectPages, pageCount])

  // Only shown for single PDFs with more than 1 page
  if (
    !documentItem ||
    !isPdfExtension(documentItem.extension) ||
    pageCount <= 1
  )
    return null

  const handleToggleSwitch = (isSelected: boolean) => {
    anchorPageRef.current = null
    updateConfig((draft) => {
      draft.shouldSelectPages = isSelected
      if (isSelected && draft.selectedPages === undefined) {
        draft.selectedPages = makeAllPages(pageCount)
      }
    })
  }

  const handleSelectAll = () => {
    anchorPageRef.current = null
    updateConfig((draft) => {
      draft.selectedPages = makeAllPages(pageCount)
    })
  }

  const handleUnselectAll = () => {
    anchorPageRef.current = null
    updateConfig((draft) => {
      draft.selectedPages = []
    })
  }

  const handleResetAll = () => {
    anchorPageRef.current = null
    updateConfig((draft) => {
      draft.selectedPages = makeAllPages(pageCount)
      draft.pageOrder = undefined
      draft.pageRotations = undefined
      draft.splitPages = false
    })
  }

  const handleReorderDrop = (
    fromPage: number,
    targetPage: number,
    side: 'before' | 'after',
  ) => {
    if (shouldDisableInput || fromPage === targetPage) return
    const nextOrder = [...displayOrder]
    const fromIdx = nextOrder.indexOf(fromPage)
    if (fromIdx === -1) return
    nextOrder.splice(fromIdx, 1)
    const targetIdx = nextOrder.indexOf(targetPage)
    if (targetIdx === -1) return
    const insertIdx = side === 'before' ? targetIdx : targetIdx + 1
    nextOrder.splice(insertIdx, 0, fromPage)
    const isIdentity = nextOrder.every((p, idx) => p === idx + 1)
    updateConfig((draft) => {
      draft.pageOrder = isIdentity ? undefined : nextOrder
    })
  }

  const handleTilePointerDown = (
    pageNum: number,
    evt: React.PointerEvent<HTMLButtonElement>,
  ) => {
    if (shouldDisableInput || evt.button !== 0) return
    dragStateRef.current = {
      pageNum,
      startX: evt.clientX,
      startY: evt.clientY,
      isDragging: false,
      over: null,
    }

    const handlePointerMove = (moveEvt: PointerEvent) => {
      const state = dragStateRef.current
      if (!state) return
      if (!state.isDragging) {
        const dx = moveEvt.clientX - state.startX
        const dy = moveEvt.clientY - state.startY
        if (Math.hypot(dx, dy) < 6) return
        state.isDragging = true
        setDraggedPage(state.pageNum)
      }
      const el = document
        .elementFromPoint(moveEvt.clientX, moveEvt.clientY)
        ?.closest<HTMLElement>('[data-page-tile]')
      const overAttr = el?.dataset.pageTile
      const overNum = overAttr ? Number.parseInt(overAttr, 10) : null
      let nextOver: { pageNum: number; side: 'before' | 'after' } | null = null
      if (
        el &&
        overNum &&
        !Number.isNaN(overNum) &&
        overNum !== state.pageNum
      ) {
        const rect = el.getBoundingClientRect()
        const side =
          moveEvt.clientX < rect.left + rect.width / 2 ? 'before' : 'after'
        nextOver = { pageNum: overNum, side }
      }
      if (
        state.over?.pageNum !== nextOver?.pageNum ||
        state.over?.side !== nextOver?.side
      ) {
        state.over = nextOver
        setDragOver(nextOver)
      }
    }

    const handlePointerUp = () => {
      window.removeEventListener('pointermove', handlePointerMove)
      window.removeEventListener('pointerup', handlePointerUp)
      window.removeEventListener('pointercancel', handlePointerUp)
      const state = dragStateRef.current
      dragStateRef.current = null
      if (state?.isDragging) {
        suppressNextClickRef.current = true
        if (state.over) {
          handleReorderDrop(state.pageNum, state.over.pageNum, state.over.side)
        }
      }
      setDraggedPage(null)
      setDragOver(null)
    }

    window.addEventListener('pointermove', handlePointerMove)
    window.addEventListener('pointerup', handlePointerUp)
    window.addEventListener('pointercancel', handlePointerUp)
  }

  const handleRotatePage = (pageNum: number, delta: -90 | 90) => {
    if (shouldDisableInput) return
    updateConfig((draft) => {
      const next: Record<number, number> = { ...(draft.pageRotations ?? {}) }
      const updated = normalizeRotation((next[pageNum] ?? 0) + delta)
      if (updated === 0) {
        delete next[pageNum]
      } else {
        next[pageNum] = updated
      }
      draft.pageRotations = Object.keys(next).length > 0 ? next : undefined
    })
  }

  const handleRotateSelected = (delta: -90 | 90) => {
    if (shouldDisableInput || selectedSet.size === 0) return
    updateConfig((draft) => {
      const next: Record<number, number> = { ...(draft.pageRotations ?? {}) }
      for (const pageNum of selectedSet) {
        const updated = normalizeRotation((next[pageNum] ?? 0) + delta)
        if (updated === 0) {
          delete next[pageNum]
        } else {
          next[pageNum] = updated
        }
      }
      draft.pageRotations = Object.keys(next).length > 0 ? next : undefined
    })
  }

  const handleTileDoubleClick = (pageNum: number) => {
    const live = appProxy.state.media[mediaIndex]
    if (live?.type !== 'document') return
    let targetPage = pageNum
    if (
      documentItem?.compressedFile?.isSuccessful &&
      orderedSelectedPages &&
      orderedSelectedPages.length > 0
    ) {
      const idx = orderedSelectedPages.indexOf(pageNum)
      if (idx === -1) return
      targetPage = idx + 1
    }
    live.jumpToPageRequest = { page: targetPage, seq: Date.now() }
  }

  const handleTileClick = (
    pageNum: number,
    evt: React.MouseEvent<HTMLButtonElement>,
  ) => {
    if (suppressNextClickRef.current) {
      suppressNextClickRef.current = false
      return
    }
    if (shouldDisableInput) return

    if (evt.shiftKey) {
      const anchor = anchorPageRef.current ?? 1
      const start = Math.min(anchor, pageNum)
      const end = Math.max(anchor, pageNum)
      const next = new Set(selectedSet)
      for (let p = start; p <= end; p++) {
        next.add(p)
      }
      anchorPageRef.current = pageNum
      updateConfig((draft) => {
        draft.selectedPages = [...next].sort((a, b) => a - b)
      })
      return
    }

    const next = new Set(selectedSet)
    if (next.has(pageNum)) {
      next.delete(pageNum)
    } else {
      next.add(pageNum)
    }
    anchorPageRef.current = pageNum
    updateConfig((draft) => {
      draft.selectedPages = [...next].sort((a, b) => a - b)
    })
  }

  const selectedCount = selectedSet.size
  const hasRotations = Boolean(
    config.pageRotations &&
      Object.values(config.pageRotations).some(
        (deg) => normalizeRotation(deg) !== 0,
      ),
  )
  const isReordered = displayOrder.some((p, idx) => p !== idx + 1)
  const isImageOutput = isDocumentImageExtension(config.convertToExtension)
  const isModified =
    selectedCount !== pageCount ||
    hasRotations ||
    isReordered ||
    (!isImageOutput && Boolean(config.splitPages))

  return (
    <div>
      <Switch
        isSelected={Boolean(config.shouldSelectPages)}
        onValueChange={handleToggleSwitch}
        isDisabled={shouldDisableInput}
      >
        <p className="text-gray-600 dark:text-gray-400 text-sm mr-2 w-full">
          {t('documentSettings.pageSelection.label')}
        </p>
      </Switch>

      <AnimatePresence mode="wait">
        {config.shouldSelectPages ? (
          <Card
            className={cn(
              'px-2.5 my-2 pb-3 pt-2.5 shadow-none',
              glassEdge,
              'dark:bg-gradient-to-b dark:from-white/[0.035] dark:to-transparent',
            )}
          >
            <motion.div {...slideDownTransition} className="space-y-2.5">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-1">
                  <Button
                    size="sm"
                    variant="flat"
                    isDisabled={
                      shouldDisableInput || selectedCount === pageCount
                    }
                    onPress={handleSelectAll}
                    className="h-6 min-w-0 px-2 text-[11px]"
                  >
                    {t('documentSettings.pageSelection.selectAll')}
                  </Button>
                  <Button
                    size="sm"
                    variant="flat"
                    isDisabled={shouldDisableInput || selectedCount === 0}
                    onPress={handleUnselectAll}
                    className="h-6 min-w-0 px-2 text-[11px]"
                  >
                    {t('documentSettings.pageSelection.unselectAll')}
                  </Button>
                  <Tooltip
                    content={t('documentSettings.pageSelection.rotateLeft')}
                  >
                    <Button
                      size="sm"
                      variant="flat"
                      isIconOnly
                      isDisabled={shouldDisableInput || selectedCount === 0}
                      onPress={() => handleRotateSelected(-90)}
                      className="h-6 w-6 min-w-0"
                    >
                      <Icon name="rotateLeft" size={12} />
                    </Button>
                  </Tooltip>
                  <Tooltip
                    content={t('documentSettings.pageSelection.rotateRight')}
                  >
                    <Button
                      size="sm"
                      variant="flat"
                      isIconOnly
                      isDisabled={shouldDisableInput || selectedCount === 0}
                      onPress={() => handleRotateSelected(90)}
                      className="h-6 w-6 min-w-0"
                    >
                      <Icon
                        name="rotateLeft"
                        size={12}
                        className="-scale-x-100"
                      />
                    </Button>
                  </Tooltip>
                </div>
                <span className="text-[11px] tabular-nums text-zinc-500 dark:text-zinc-400">
                  {selectedCount} / {pageCount}
                </span>
              </div>

              <TextInput
                size="sm"
                placeholder={t(
                  'documentSettings.pageSelection.rangePlaceholder',
                )}
                value={rangeText}
                isDisabled={shouldDisableInput}
                onFocus={() => {
                  isEditingRangeRef.current = true
                }}
                onChange={(evt) => setRangeText(evt.target.value)}
                onBlur={() => {
                  isEditingRangeRef.current = false
                  commitRangeInput(rangeText)
                }}
                onKeyDown={(evt) => {
                  if (evt.key === 'Enter') {
                    evt.preventDefault()
                    isEditingRangeRef.current = false
                    commitRangeInput(rangeText)
                    evt.currentTarget.blur()
                  }
                }}
                classNames={{
                  inputWrapper: 'h-7 min-h-7 px-2',
                  input: 'text-xs tabular-nums',
                }}
                endContent={
                  <Tooltip
                    content={t('documentSettings.pageSelection.rangeHint')}
                    aria-label={t('documentSettings.pageSelection.rangeHint')}
                  >
                    <span className="inline-flex items-center text-zinc-400 hover:text-zinc-600 dark:text-zinc-500 dark:hover:text-zinc-300 cursor-default">
                      <Icon name="info" size={14} />
                    </span>
                  </Tooltip>
                }
              />

              <ScrollShadow
                hideScrollBar
                className="max-h-[210px] overflow-y-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden select-none"
              >
                <div className="grid grid-cols-4 gap-1.5 py-0.5 px-1">
                  {displayOrder.map((pageNum) => {
                    const isSelected = selectedSet.has(pageNum)
                    const isCurrent = pageNum === currentPreviewPage
                    const rotation = normalizeRotation(
                      config.pageRotations?.[pageNum] ?? 0,
                    )
                    const isDragging = draggedPage === pageNum
                    const dropSide =
                      dragOver?.pageNum === pageNum && draggedPage !== pageNum
                        ? dragOver.side
                        : null
                    return (
                      <motion.div
                        key={pageNum}
                        layout="position"
                        transition={{
                          type: 'spring',
                          stiffness: 500,
                          damping: 35,
                        }}
                        data-page-tile={pageNum}
                        className={cn(
                          'relative group rounded-xl transition-opacity',
                          isDragging && 'opacity-40',
                        )}
                      >
                        {dropSide ? (
                          <div
                            aria-hidden
                            className={cn(
                              'pointer-events-none absolute top-1 bottom-1 w-0.5 rounded-full bg-primary z-20',
                              dropSide === 'before'
                                ? '-left-[4px]'
                                : '-right-[4px]',
                            )}
                          />
                        ) : null}
                        <button
                          ref={(el) => {
                            if (el) {
                              tileRefs.current.set(pageNum, el)
                            } else {
                              tileRefs.current.delete(pageNum)
                            }
                          }}
                          type="button"
                          disabled={shouldDisableInput}
                          aria-current={isCurrent ? 'page' : undefined}
                          onPointerDown={(evt) =>
                            handleTilePointerDown(pageNum, evt)
                          }
                          onClick={(evt) => handleTileClick(pageNum, evt)}
                          onDoubleClick={() => handleTileDoubleClick(pageNum)}
                          className={cn(
                            'relative w-full h-11 rounded-xl border text-xs font-medium tabular-nums transition-colors flex flex-col items-center justify-center',
                            !shouldDisableInput &&
                              (draggedPage != null
                                ? 'cursor-grabbing'
                                : 'cursor-grab'),
                            isSelected
                              ? 'border-primary bg-primary/15 text-primary dark:bg-primary/20'
                              : 'border-zinc-200 dark:border-zinc-700/80 bg-transparent text-zinc-500 dark:text-zinc-400 hover:border-zinc-400 dark:hover:border-zinc-500',
                            shouldDisableInput &&
                              'opacity-50 pointer-events-none',
                          )}
                        >
                          <span className={cn(isCurrent && 'font-semibold')}>
                            {pageNum}
                          </span>
                          {rotation !== 0 ? (
                            <span className="text-[9px] leading-none opacity-75 mt-0.5">
                              {rotation}°
                            </span>
                          ) : null}
                          {/* The page shown in the preview, marked under its number */}
                          {isCurrent ? (
                            <span
                              aria-hidden
                              className="pointer-events-none absolute bottom-1 left-1/2 h-1 w-1 -translate-x-1/2 rounded-full bg-primary"
                            />
                          ) : null}
                        </button>

                        {!shouldDisableInput ? (
                          <>
                            <button
                              type="button"
                              aria-label={t(
                                'documentSettings.pageSelection.rotateLeft',
                              )}
                              onClick={(evt) => {
                                evt.stopPropagation()
                                handleRotatePage(pageNum, -90)
                              }}
                              className={cn(
                                'absolute left-0.5 inset-y-0 my-auto h-6 w-4 rounded-md flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity hover:bg-black/10 dark:hover:bg-white/10',
                                isSelected
                                  ? 'text-primary'
                                  : 'text-zinc-500 dark:text-zinc-400',
                              )}
                            >
                              <Icon name="rotateLeft" size={11} />
                            </button>
                            <button
                              type="button"
                              aria-label={t(
                                'documentSettings.pageSelection.rotateRight',
                              )}
                              onClick={(evt) => {
                                evt.stopPropagation()
                                handleRotatePage(pageNum, 90)
                              }}
                              className={cn(
                                'absolute right-0.5 inset-y-0 my-auto h-6 w-4 rounded-md flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity hover:bg-black/10 dark:hover:bg-white/10',
                                isSelected
                                  ? 'text-primary'
                                  : 'text-zinc-500 dark:text-zinc-400',
                              )}
                            >
                              <Icon
                                name="rotateLeft"
                                size={11}
                                className="-scale-x-100"
                              />
                            </button>
                          </>
                        ) : null}
                      </motion.div>
                    )
                  })}
                </div>
              </ScrollShadow>

              {!isImageOutput ? (
                <div className="pt-1">
                  <Switch
                    size="sm"
                    isSelected={Boolean(config.splitPages)}
                    onValueChange={(isSelected) =>
                      updateConfig((draft) => {
                        draft.splitPages = isSelected
                        // One target size cannot cover each split file, so split is quality-only
                        if (isSelected) draft.shouldUseTargetSize = false
                      })
                    }
                    isDisabled={shouldDisableInput || isMergeBatch}
                  >
                    <span className="text-xs text-gray-600 dark:text-gray-400">
                      {t('documentSettings.pageSelection.splitPages')}
                    </span>
                    {isMergeBatch ? (
                      <InfoTooltip
                        content={t(
                          'documentSettings.pageSelection.splitDisabledByMerge',
                        )}
                      />
                    ) : null}
                  </Switch>
                </div>
              ) : null}

              <div className="flex items-center justify-between gap-2">
                {selectedCount === 0 ? (
                  <p className="text-[11px] text-danger">
                    {t('documentSettings.pageSelection.selectAtLeastOne')}
                  </p>
                ) : (
                  <p className="text-[11px] text-zinc-500 dark:text-zinc-400">
                    {t('documentSettings.pageSelection.shiftHint')}
                  </p>
                )}
                <Button
                  size="sm"
                  variant="flat"
                  color="danger"
                  isDisabled={shouldDisableInput || !isModified}
                  onPress={handleResetAll}
                  className="h-6 min-w-0 px-2 text-[11px] shrink-0"
                >
                  {t('documentSettings.pageSelection.resetAll')}
                </Button>
              </div>
            </motion.div>
          </Card>
        ) : null}
      </AnimatePresence>
      <Divider className="my-3" />
    </div>
  )
}

export default PageSelection
