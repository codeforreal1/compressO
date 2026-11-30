import { core } from '@tauri-apps/api'
import { AnimatePresence, motion } from 'framer-motion'
import {
  lazy,
  type ReactNode,
  Suspense,
  useCallback,
  useEffect,
  useState,
} from 'react'
import { useTranslation } from 'react-i18next'
import { useSnapshot } from 'valtio'

import Button from '@/components/Button'
import Card from '@/components/Card'
import Code from '@/components/Code'
import Divider from '@/components/Divider'
import Icon from '@/components/Icon'
import Image from '@/components/Image'
import ScrollShadow from '@/components/ScrollShadow'
import Spinner from '@/components/Spinner'
import { toast } from '@/components/Toast'
import Tooltip from '@/components/Tooltip'

const PdfViewer = lazy(() => import('@/components/PdfViewer'))

import {
  copyFilesToClipboard,
  showItemInFileManager,
} from '@/tauri/commands/fs'
import type { DocumentPageOutputItem } from '@/types/app'
import { zoomInStaggerAnimation } from '@/utils/animation'
import { glassEdge } from '@/utils/glass'
import { cn } from '@/utils/tailwind'
import ExitMedia from './ExitMedia'
import OutputSizeSummary from './OutputSizeSummary'
import { appProxy } from '../-state'

type PreviewDocumentPagesProps = {
  mediaIndex: number
  /** Shown at the end of the header (e.g. the Close button of a batch's media) */
  headerEnd?: ReactNode
  /** A media of a batch is closed with its own button, not the batch's exit */
  showExit?: boolean
}

function getExtensionFromFileName(fileName: string): string {
  const dot = fileName.lastIndexOf('.')
  return dot !== -1 ? fileName.slice(dot + 1).toUpperCase() : ''
}

/** Exported PDF page images, shown using the same batch-card UI as PreviewClips */
function PreviewDocumentPages({
  mediaIndex,
  headerEnd,
  showExit = true,
}: PreviewDocumentPagesProps) {
  const { t } = useTranslation()
  const {
    state: { media },
  } = useSnapshot(appProxy)
  const mediaFile = media[mediaIndex]
  const pages =
    mediaFile?.type === 'document'
      ? (mediaFile.compressedFile?.pageOutputs ?? [])
      : []
  const [previewPage, setPreviewPage] = useState<DocumentPageOutputItem | null>(
    null,
  )
  const previewPageSrc = previewPage
    ? previewPage.savedPath
      ? core.convertFileSrc(previewPage.savedPath)
      : previewPage.path
    : null

  useEffect(() => {
    appProxy.state.isPreviewingClip = !!previewPage
    return () => {
      appProxy.state.isPreviewingClip = false
    }
  }, [previewPage])

  useEffect(() => {
    if (!previewPage) return
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault()
        setPreviewPage(null)
      }
    }
    window.addEventListener('keydown', handleKeyDown)
    return () => {
      window.removeEventListener('keydown', handleKeyDown)
    }
  }, [previewPage])

  const handleCopy = useCallback(
    async (page: DocumentPageOutputItem) => {
      const targetPath = page.savedPath ?? page.pathRaw
      if (!targetPath) return
      try {
        await copyFilesToClipboard([
          { path: targetPath, fileName: page.fileName },
        ])
        toast.success(t('common.copied'))
      } catch {}
    },
    [t],
  )

  const handleOpenInFileManager = useCallback(
    async (page: DocumentPageOutputItem) => {
      const targetPath = page.savedPath ?? page.pathRaw
      if (!targetPath) return
      try {
        await showItemInFileManager(targetPath)
      } catch {}
    },
    [],
  )

  if (previewPage && previewPageSrc) {
    const ext = getExtensionFromFileName(previewPage.fileName)
    return (
      <div
        className="relative flex h-full w-full flex-col justify-center"
        role="dialog"
        aria-label={previewPage.fileName}
      >
        <div className="z-[1] flex w-full items-center justify-between gap-2 pb-4">
          <div className="flex min-w-0 items-center gap-1">
            <Code
              size="sm"
              className="min-w-0 max-w-[35%] rounded-xl px-4 text-xs truncate"
            >
              {previewPage.fileName}
            </Code>
            <div className="ml-2 flex shrink-0 items-center gap-2">
              <span className="text-xs font-medium text-primary tabular-nums">
                #{previewPage.originalPage}
              </span>
              <Divider orientation="vertical" className="h-4" />
              <span className="text-sm font-bold">{previewPage.size}</span>
              {ext ? (
                <>
                  <Divider orientation="vertical" className="h-4" />
                  <span className="text-xs text-gray-500 dark:text-gray-400">
                    {ext}
                  </span>
                </>
              ) : null}
            </div>
          </div>
          <div className="flex items-center gap-2">
            <Tooltip
              content={t('batch.copyOutput')}
              aria-label={t('batch.copyOutput')}
            >
              <Button
                size="sm"
                isIconOnly
                variant="flat"
                onPress={() => handleCopy(previewPage)}
              >
                <Icon name="copy" size={24} />
              </Button>
            </Tooltip>
            <Tooltip
              content={t('common.showInFileManager')}
              aria-label={t('common.showInFileManager')}
            >
              <Button
                size="sm"
                isIconOnly
                variant="flat"
                onPress={() => handleOpenInFileManager(previewPage)}
              >
                <Icon name="fileExplorer" size={18} />
              </Button>
            </Tooltip>
            <Button
              size="sm"
              variant="flat"
              radius="md"
              className="h-7"
              onPress={() => setPreviewPage(null)}
            >
              {t('common.close')}
            </Button>
          </div>
        </div>

        <div className="flex min-h-0 flex-1 items-center justify-center">
          {ext === 'PDF' ? (
            <Suspense
              fallback={
                <div className="flex items-center justify-center w-full h-full">
                  <Spinner />
                </div>
              }
            >
              <PdfViewer src={previewPageSrc} initialPageCount={1} />
            </Suspense>
          ) : (
            <Image
              src={previewPageSrc}
              alt={previewPage.fileName}
              className="max-h-full max-w-full object-contain rounded-2xl border-1 border-zinc-200 dark:border-zinc-800"
            />
          )}
        </div>
      </div>
    )
  }

  return (
    <div className="grid h-[calc(100vh-110px)] max-h-full min-h-0 w-full min-w-0 grid-rows-[auto_minmax(0,1fr)_auto] overflow-hidden">
      <div className="flex w-full min-w-0 items-center gap-2 pb-4">
        <div className="flex flex-1 min-w-0 items-center gap-1">
          {showExit ? <ExitMedia /> : null}
          <Code
            size="sm"
            className="min-w-0 max-w-[25%] rounded-xl px-4 text-xs truncate"
          >
            {mediaFile?.fileName ?? ''}
          </Code>
          {pages.length > 0 ? (
            <span className="ml-1 shrink-0 text-xs font-medium text-primary tabular-nums">
              {pages.length}
            </span>
          ) : null}
        </div>
        {headerEnd ? <div className="shrink-0">{headerEnd}</div> : null}
      </div>

      <ScrollShadow
        className="min-h-0 w-full overflow-y-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
        hideScrollBar
      >
        <AnimatePresence mode="wait">
          <motion.div
            variants={zoomInStaggerAnimation.container}
            initial="hidden"
            animate="show"
            exit="hidden"
            className="grid min-w-0 grid-cols-1 md:grid-cols-2 2xl:grid-cols-3 3xl:grid-cols-4 gap-4 pb-4"
          >
            {pages.map((page) => {
              const ext = getExtensionFromFileName(page.fileName)
              return (
                <motion.div
                  key={`${page.originalPage}-${page.pathRaw}`}
                  layout
                  variants={zoomInStaggerAnimation.item}
                  role="button"
                  tabIndex={0}
                  onDoubleClick={() => setPreviewPage(page)}
                  onKeyDown={(event) => {
                    if (event.key === 'Enter' || event.key === ' ') {
                      event.preventDefault()
                      setPreviewPage(page)
                    }
                  }}
                  className={cn(
                    'relative min-w-0 cursor-pointer overflow-hidden rounded-xl transition-colors',
                    glassEdge,
                    'hover:border-zinc-300 dark:hover:border-white/20',
                  )}
                >
                  <Card
                    className="w-full min-w-0 bg-zinc-100/5 dark:bg-zinc-900 rounded-none overflow-hidden"
                    radius="lg"
                  >
                    <div className="relative w-full overflow-hidden bg-zinc-100/60 dark:bg-zinc-950/60">
                      {ext === 'PDF' && !page.thumbnailPath ? (
                        <div className="w-full h-[180px] hlg:h-[220px] flex items-center justify-center">
                          <Icon
                            name="document"
                            size={56}
                            className="text-primary/80"
                          />
                        </div>
                      ) : (
                        <Image
                          src={
                            ext === 'PDF'
                              ? (page.thumbnailPath ?? page.path)
                              : page.savedPath
                                ? core.convertFileSrc(page.savedPath)
                                : page.path
                          }
                          alt={page.fileName}
                          className="w-full max-w-[unset] h-[180px] hlg:h-[220px] object-contain drop-shadow-xl rounded-xl p-2"
                          removeWrapper
                        />
                      )}
                      <div
                        className="absolute top-2 left-2 z-10 flex gap-2 items-center"
                        onClick={(event) => event.stopPropagation()}
                        onDoubleClick={(event) => event.stopPropagation()}
                        onKeyDown={(event) => event.stopPropagation()}
                      >
                        <Tooltip
                          content={t('batch.copyOutput')}
                          aria-label={t('batch.copyOutput')}
                        >
                          <Button
                            size="sm"
                            isIconOnly
                            onPress={() => handleCopy(page)}
                            className="rounded-full text-white"
                          >
                            <Icon
                              name="copy"
                              size={28}
                              className="text-primary"
                            />
                          </Button>
                        </Tooltip>
                        <Tooltip
                          content={t('common.showInFileManager')}
                          aria-label={t('common.showInFileManager')}
                        >
                          <Button
                            size="sm"
                            isIconOnly
                            onPress={() => handleOpenInFileManager(page)}
                            className="p-2 rounded-full text-white"
                          >
                            <Icon
                              name="fileExplorer"
                              size={20}
                              className="text-primary"
                            />
                          </Button>
                        </Tooltip>
                      </div>
                    </div>
                    <section className="min-w-0 px-3 py-2 mt-1">
                      <p className="font-medium text-sm truncate tabular-nums">
                        #{page.originalPage}
                      </p>
                      <p className="text-xs text-gray-500 dark:text-gray-400 truncate">
                        {page.fileName}
                      </p>
                      <Divider className="mt-2" />
                      <section className="flex min-h-[48px] items-center justify-between gap-2 text-[12px]">
                        <p className="text-[16px] font-bold">{page.size}</p>
                        {ext ? (
                          <p className="text-gray-500 dark:text-gray-400 font-medium">
                            {ext}
                          </p>
                        ) : null}
                      </section>
                    </section>
                  </Card>
                </motion.div>
              )
            })}
          </motion.div>
        </AnimatePresence>
      </ScrollShadow>
      <section className="shrink-0 pt-2 sm:pt-4">
        <OutputSizeSummary mediaIndex={mediaIndex} />
      </section>
    </div>
  )
}

export default PreviewDocumentPages
