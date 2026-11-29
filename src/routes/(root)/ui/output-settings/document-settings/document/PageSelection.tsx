import { AnimatePresence, motion } from 'framer-motion'
import { useEffect, useMemo, useRef } from 'react'
import { useTranslation } from 'react-i18next'

import Button from '@/components/Button'
import Card from '@/components/Card'
import Icon from '@/components/Icon'
import ScrollShadow from '@/components/ScrollShadow'
import Switch from '@/components/Switch'
import Tooltip from '@/components/Tooltip'
import { slideDownTransition } from '@/utils/animation'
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

function PageSelection({ mediaIndex }: PageSelectionProps) {
  const { t } = useTranslation()
  const { documentItem, config, shouldDisableInput, updateConfig } =
    useDocumentConfig(mediaIndex)

  const pageCount = documentItem?.documentInfoRaw?.pageCount ?? 0
  const rawPreviewPage = documentItem?.currentPreviewPage ?? 1
  const anchorPageRef = useRef<number | null>(null)
  const tileRefs = useRef<Map<number, HTMLButtonElement>>(new Map())

  const sortedSelectedPages = useMemo(() => {
    if (!config.shouldSelectPages) return null
    const list = config.selectedPages ?? makeAllPages(pageCount)
    return [...list].sort((a, b) => a - b)
  }, [config.shouldSelectPages, config.selectedPages, pageCount])

  const selectedSet = useMemo(
    () => new Set(sortedSelectedPages ?? []),
    [sortedSelectedPages],
  )

  // After compression, PdfViewer displays the compressed PDF whose 1-based page k
  // corresponds to sortedSelectedPages[k - 1] in the original document.
  const currentPreviewPage =
    documentItem?.compressedFile?.isSuccessful &&
    sortedSelectedPages &&
    sortedSelectedPages.length > 0
      ? (sortedSelectedPages[rawPreviewPage - 1] ?? rawPreviewPage)
      : rawPreviewPage

  // Sync the right-side grid scroll position with the currently viewed page in PdfViewer
  useEffect(() => {
    if (!config.shouldSelectPages || pageCount <= 1) return
    const tile = tileRefs.current.get(currentPreviewPage)
    tile?.scrollIntoView({ behavior: 'smooth', block: 'nearest' })
  }, [currentPreviewPage, config.shouldSelectPages, pageCount])

  // Only shown for single PDFs with more than 1 page
  if (!documentItem || pageCount <= 1) return null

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
      draft.pageRotations = undefined
    })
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

  const handleTileClick = (
    pageNum: number,
    evt: React.MouseEvent<HTMLButtonElement>,
  ) => {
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
  const isModified = selectedCount !== pageCount || hasRotations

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
          <Card className="px-2.5 my-2 pb-3 pt-2.5 shadow-none border-1 dark:border-none">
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

              <ScrollShadow
                hideScrollBar
                className="max-h-[210px] overflow-y-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden select-none"
              >
                <div className="grid grid-cols-4 gap-1.5 py-0.5">
                  {Array.from({ length: pageCount }, (_, i) => {
                    const pageNum = i + 1
                    const isSelected = selectedSet.has(pageNum)
                    const isCurrent = pageNum === currentPreviewPage
                    const rotation = normalizeRotation(
                      config.pageRotations?.[pageNum] ?? 0,
                    )
                    return (
                      <div key={pageNum} className="relative group">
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
                          onClick={(evt) => handleTileClick(pageNum, evt)}
                          className={cn(
                            'w-full h-11 rounded-xl border text-xs font-medium tabular-nums transition-colors flex flex-col items-center justify-center',
                            isSelected
                              ? 'border-primary bg-primary/15 text-primary dark:bg-primary/20'
                              : 'border-zinc-200 dark:border-zinc-700/80 bg-transparent text-zinc-500 dark:text-zinc-400 hover:border-zinc-400 dark:hover:border-zinc-500',
                            shouldDisableInput &&
                              'opacity-50 pointer-events-none',
                          )}
                        >
                          <span
                            className={cn(
                              isCurrent &&
                                'px-1.5 py-0.5 rounded-md border border-current font-semibold leading-none',
                            )}
                          >
                            {pageNum}
                          </span>
                          {rotation !== 0 ? (
                            <span className="text-[9px] leading-none opacity-75 mt-0.5">
                              {rotation}°
                            </span>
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
                      </div>
                    )
                  })}
                </div>
              </ScrollShadow>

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
    </div>
  )
}

export default PageSelection
