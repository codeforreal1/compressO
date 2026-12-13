import { AnimatePresence, motion } from 'framer-motion'
import React, { useCallback, useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useSnapshot } from 'valtio'

import Button from '@/components/Button'
import Code from '@/components/Code'
import Divider from '@/components/Divider'
import Icon from '@/components/Icon'
import Image from '@/components/Image'
import { CircularProgress } from '@/components/Progress'
import Spinner from '@/components/Spinner'
import Switch from '@/components/Switch'
import { toast } from '@/components/Toast'
import Tooltip from '@/components/Tooltip'
import * as constants from '@/constants'
import { showItemInFileManager } from '@/tauri/commands/fs'
import { isAudioExtension } from '@/types/compression'
import { Ripple } from '@/ui/Patterns/Ripple'
import { slideUpTransition, zoomInTransition } from '@/utils/animation'
import { formatBytes } from '@/utils/fs'
import {
  BYTES_PER_KB,
  DEFAULT_IMAGE_TARGET_SIZE_IN_KB,
  formatImageTargetSize,
  supportsImageTargetSize,
} from '@/utils/imageTargetSize'
import { isOverlayOpen, isTextEntryElement } from '@/utils/keyboard'
import { isOutputPreviewPending } from '@/utils/outputPreview'
import { formatDuration } from '@/utils/string'
import { cn } from '@/utils/tailwind'
import { isVideoPreviewAvailable } from '@/utils/video'
import DocumentInfo from './DocumentInfo'
import ExitMedia from './ExitMedia'
import ImageInfo from './ImageInfo'
import MediaOutputCompareSlider from './MediaOutputCompareSlider'
import MediaThumbnail from './MediaThumbnail'
import OutputOptions from './OutputOptions'
import OutputSizeSummary from './OutputSizeSummary'
import styles from './styles.module.css'
import VideoInfo from './VideoInfo'
import { pickMediaToAdd } from '../-media'
import { appProxy } from '../-state'

type PreviewSingleMediaProps = {
  mediaIndex: number
  /**
   * Shown at the end of the header, also while editing (e.g. the Apply & Reset of a media
   * customized in a batch)
   */
  headerEnd?: React.ReactNode
}

/** A media of a batch has its settings shown while customizing it */
function PreviewSingleMedia({
  mediaIndex,
  headerEnd,
}: PreviewSingleMediaProps) {
  const { t } = useTranslation()

  const {
    state: {
      media,
      isProcessCompleted,
      isCompressing,
      isSaving,
      showMediaInfo,
      isLoadingMediaFiles,
      isWaitingForDropZone,
      isEstimatingSize,
    },
  } = useSnapshot(appProxy)
  const mediaFile = media.length > 0 ? media[mediaIndex] : null
  const {
    size: mediaSize,
    dimensions,
    extension: mediaExtension,
    compressionProgress,
    compressedFile,
    thumbnailPath,
  } = mediaFile ?? {}
  const estimatedOutputSize =
    mediaFile?.type === 'video' ? mediaFile.estimatedOutputSize : null
  const targetSizeRound =
    mediaFile?.type === 'video' ? mediaFile.targetSizeRound : null
  // An image or document compressed to a size, to say so when it could not be reached
  const targetSizeInKB =
    mediaFile?.type === 'image' &&
    mediaFile.config.shouldUseTargetSize &&
    supportsImageTargetSize(
      mediaFile.extension,
      mediaFile.config.convertToExtension,
    )
      ? (mediaFile.config.targetSizeInKB ?? DEFAULT_IMAGE_TARGET_SIZE_IN_KB)
      : mediaFile?.type === 'document' &&
          mediaFile.config.shouldUseTargetSize &&
          !mediaFile.config.isLossless
        ? (mediaFile.config.targetSizeInKB ?? 1000)
        : null
  const { videoDuration, fps } =
    mediaFile?.type === 'video' ? (mediaFile ?? {}) : {}
  const {
    isVideoTransformEditMode,
    isVideoTrimEditMode,
    isVideoWatermarkEditMode,
  } = mediaFile?.type === 'video' ? (mediaFile?.config ?? {}) : {}
  const { isImageTransformEditMode, isImageWatermarkEditMode } =
    mediaFile?.type === 'image' ? (mediaFile?.config ?? {}) : {}

  // With a transform (crop, rotation, flip) or watermark, the preview shows the edited media;
  // this switch shows the original instead, to compare
  const hasTransformPreview =
    mediaFile?.type === 'image'
      ? !!mediaFile.config.shouldTransformImage &&
        !!mediaFile.config.transformImageConfig?.transformHistory?.length
      : mediaFile?.type === 'video'
        ? !!mediaFile.config.shouldTransformVideo &&
          !!mediaFile.config.transformVideoConfig?.transformHistory?.length
        : false
  const isSvgImageOutput =
    mediaFile?.type === 'image' &&
    (mediaFile.config.convertToExtension === 'svg' ||
      (mediaFile.extension === 'svg' &&
        mediaFile.config.convertToExtension === '-'))
  const hasWatermarkPreview =
    (mediaFile?.type === 'video' &&
      !mediaFile.isAudioFile &&
      !isAudioExtension(mediaFile.config.convertToExtension) &&
      !!mediaFile.config.shouldWatermarkVideo &&
      !!mediaFile.config.watermarkVideoConfig?.imagePath) ||
    (mediaFile?.type === 'image' &&
      !isSvgImageOutput &&
      !!mediaFile.config.shouldWatermarkImage &&
      !!mediaFile.config.watermarkImageConfig?.imagePath)
  const hasEditsPreview = hasTransformPreview || hasWatermarkPreview
  // On by default; remembers the user's last choice, like Compare
  const [showOriginal, setShowOriginal] = useState(
    () => localStorage.getItem(constants.showEdits) === 'false',
  )
  // Back to the edited preview when editing again
  useEffect(() => {
    if (
      isVideoTransformEditMode ||
      isImageTransformEditMode ||
      isVideoWatermarkEditMode ||
      isImageWatermarkEditMode
    ) {
      setShowOriginal(false)
    }
  }, [
    isVideoTransformEditMode,
    isImageTransformEditMode,
    isVideoWatermarkEditMode,
    isImageWatermarkEditMode,
  ])

  // Off by default; remembers the user's last choice
  const [compareOutput, setCompareOutput] = useState(
    () => localStorage.getItem(constants.compareOutput) === 'true',
  )
  const outputPreviewPending = isOutputPreviewPending(mediaFile, {
    isCompressing,
    isSaving,
  })
  const [mutedForPath, setMutedForPath] = useState<string | null>(null)
  const previewPathRaw = mediaFile?.pathRaw ?? null
  const isPreviewMuted = !!previewPathRaw && mutedForPath === previewPathRaw
  const togglePreviewMute = useCallback(() => {
    if (!previewPathRaw) return
    setMutedForPath((current) =>
      current === previewPathRaw ? null : previewPathRaw,
    )
  }, [previewPathRaw])

  const isAudioOutput =
    !!isProcessCompleted &&
    !outputPreviewPending &&
    isAudioExtension(mediaFile?.compressedFile?.extension)
  const hasSourceAudio =
    mediaFile?.type === 'video' &&
    (mediaFile.isAudioFile ||
      mediaFile.videoInfoRaw?.audioStreams?.length !== 0)
  const canMutePreview =
    mediaFile?.type === 'video' &&
    isVideoPreviewAvailable &&
    !outputPreviewPending &&
    !(isProcessCompleted && mediaFile.compressedFile?.extension === 'gif') &&
    (mediaFile.previewMode === 'video' || isAudioOutput) &&
    (isProcessCompleted || hasSourceAudio)

  // The original & the output side by side, for a video (in its video preview) or an image
  const canCompare =
    isProcessCompleted &&
    !outputPreviewPending &&
    !isAudioExtension(mediaFile?.compressedFile?.extension) &&
    ((mediaFile?.type === 'video' && mediaFile?.previewMode === 'video') ||
      mediaFile?.type === 'image')

  const singleFileNameDisplay =
    (isProcessCompleted
      ? mediaFile?.compressedFile?.fileNameToDisplay
      : mediaFile?.fileName) ?? ''

  const isMediaTransformEditMode =
    isVideoTransformEditMode || isImageTransformEditMode
  const isMediaTrimEditMode = isVideoTrimEditMode
  const isMediaWatermarkEditMode =
    isVideoWatermarkEditMode || isImageWatermarkEditMode
  const isEditing = !!(
    isMediaTransformEditMode ||
    isMediaTrimEditMode ||
    isMediaWatermarkEditMode
  )

  // Escape saves the crop, trim & watermark editors, like their Save buttons (the edits are kept
  // as they are made), back to the preview
  useEffect(() => {
    if (!isEditing) return
    const handleKeyDown = (e: KeyboardEvent) => {
      if (
        e.key !== 'Escape' ||
        e.repeat ||
        e.defaultPrevented ||
        e.metaKey ||
        e.ctrlKey ||
        e.altKey ||
        e.shiftKey ||
        isTextEntryElement(e.target as HTMLElement | null) ||
        isOverlayOpen()
      ) {
        return
      }
      const targetMedia = appProxy.state.media[mediaIndex]
      if (!targetMedia) return
      e.preventDefault()
      if (targetMedia.type === 'video') {
        targetMedia.config.isVideoTransformEditMode = false
        targetMedia.config.isVideoTrimEditMode = false
        targetMedia.config.isVideoWatermarkEditMode = false
      } else if (targetMedia.type === 'image') {
        targetMedia.config.isImageTransformEditMode = false
        targetMedia.config.isImageWatermarkEditMode = false
      }
    }
    // Capture phase, before the Escape of a media customized in a batch (its Apply)
    window.addEventListener('keydown', handleKeyDown, true)
    return () => {
      window.removeEventListener('keydown', handleKeyDown, true)
    }
  }, [isEditing, mediaIndex])

  // Press "m" to toggle mute/unmute on the active preview (YouTube-style)
  useEffect(() => {
    if (
      !canMutePreview ||
      !previewPathRaw ||
      isCompressing ||
      isMediaTransformEditMode
    ) {
      return
    }
    const handleKeyDown = (e: KeyboardEvent) => {
      if (
        e.key.toLowerCase() !== 'm' ||
        e.repeat ||
        e.defaultPrevented ||
        e.metaKey ||
        e.ctrlKey ||
        e.altKey ||
        e.shiftKey ||
        isTextEntryElement(e.target as HTMLElement | null) ||
        isOverlayOpen()
      ) {
        return
      }
      e.preventDefault()
      togglePreviewMute()
    }
    window.addEventListener('keydown', handleKeyDown)
    return () => {
      window.removeEventListener('keydown', handleKeyDown)
    }
  }, [
    canMutePreview,
    previewPathRaw,
    isCompressing,
    isMediaTransformEditMode,
    togglePreviewMute,
  ])

  // After the hooks, so they always run in the same order
  if (mediaIndex < 0) return

  return !isCompressing ? (
    <motion.div
      className="relative w-full h-full flex flex-col justify-center"
      {...zoomInTransition}
    >
      {!isEditing || headerEnd ? (
        // Pinned to the top of the preview: exit & the file on the left, its actions on the right
        <div className="absolute top-0 left-0 right-0 z-[1] flex justify-between items-center gap-2">
          {/* The editors take the whole preview */}
          <div
            className={cn([
              'flex flex-1 items-center gap-1 min-w-0',
              isEditing && 'invisible',
            ])}
          >
            {/* A media of a batch is closed with the batch's exit instead */}
            {media.length === 1 ? <ExitMedia /> : null}
            <Code
              size="sm"
              className="min-w-0 max-w-[25%] rounded-xl px-4 text-xs truncate"
            >
              {singleFileNameDisplay}
            </Code>
            {mediaFile?.pathRaw ? (
              <Tooltip
                content={t('common.showInFileManager')}
                aria-label={t('common.showInFileManager')}
              >
                <Button
                  size="sm"
                  variant="light"
                  isIconOnly
                  onPress={() => {
                    if (mediaFile.pathRaw) {
                      showItemInFileManager(mediaFile.pathRaw).catch(() => {
                        toast.error(t('preview.showFailed'))
                      })
                    }
                  }}
                  className="h-6 w-6 min-w-6"
                >
                  <Icon name="fileExplorer" size={14} />
                </Button>
              </Tooltip>
            ) : null}
            {canMutePreview ? (
              <Tooltip
                content={`${
                  isPreviewMuted
                    ? t('preview.unmutePreview')
                    : t('preview.mutePreview')
                } (M)`}
                aria-label={
                  isPreviewMuted
                    ? t('preview.unmutePreview')
                    : t('preview.mutePreview')
                }
              >
                <Button
                  size="sm"
                  variant="light"
                  isIconOnly
                  aria-pressed={isPreviewMuted}
                  aria-label={
                    isPreviewMuted
                      ? t('preview.unmutePreview')
                      : t('preview.mutePreview')
                  }
                  onPress={togglePreviewMute}
                  className="h-6 w-6 min-w-6"
                >
                  <Icon
                    name={isPreviewMuted ? 'audioMuted' : 'audio'}
                    size={14}
                  />
                </Button>
              </Tooltip>
            ) : null}
          </div>
          <div className="flex items-center gap-3 flex-shrink-0">
            {/* The preview's switches, together at the top right: Compare after compression, Show
                edits before */}
            {canCompare && !isEditing ? (
              <Switch
                size="xs"
                isSelected={compareOutput}
                onValueChange={(isSelected) => {
                  setCompareOutput(isSelected)
                  localStorage.setItem(
                    constants.compareOutput,
                    String(isSelected),
                  )
                }}
                aria-label={t('preview.compare')}
              >
                <span className="text-xs text-zinc-600 dark:text-zinc-400">
                  {t('preview.compare')}
                </span>
              </Switch>
            ) : null}
            {hasEditsPreview && !isProcessCompleted && !isEditing ? (
              <Switch
                size="xs"
                isSelected={!showOriginal}
                onValueChange={(isSelected) => {
                  setShowOriginal(!isSelected)
                  localStorage.setItem(constants.showEdits, String(isSelected))
                }}
                aria-label={t('preview.showEdits')}
              >
                <span className="text-xs text-zinc-600 dark:text-zinc-400">
                  {t('preview.showEdits')}
                </span>
              </Switch>
            ) : null}
            {/* Not when customizing a media of a batch, which has its own "Add more" card */}
            {media.length === 1 && !isProcessCompleted && !isEditing ? (
              <Tooltip
                content={t('batch.addMoreMedia')}
                aria-label={t('batch.addMoreMedia')}
              >
                <Button
                  size="sm"
                  variant="flat"
                  onPress={pickMediaToAdd}
                  isLoading={isLoadingMediaFiles}
                  spinner={
                    <Spinner
                      size="sm"
                      classNames={{ wrapper: 'w-3.5 h-3.5' }}
                    />
                  }
                  isDisabled={isLoadingMediaFiles}
                  className="h-7 min-w-[unset] px-3 text-xs"
                >
                  {!isLoadingMediaFiles ? (
                    <Icon name="addMedia" size={14} />
                  ) : null}
                  {t('batch.addMore')}
                </Button>
              </Tooltip>
            ) : null}
            {headerEnd}
          </div>
        </div>
      ) : null}

      {mediaFile ? (
        canCompare && compareOutput ? (
          <MediaOutputCompareSlider
            mediaIndex={mediaIndex}
            isMuted={isPreviewMuted}
          />
        ) : (
          <MediaThumbnail
            mediaIndex={mediaIndex}
            showOriginal={hasEditsPreview && showOriginal}
            isMuted={isPreviewMuted}
          />
        )
      ) : null}

      {!(isMediaTransformEditMode || isMediaTrimEditMode) ? (
        isProcessCompleted ? (
          <section className="animate-appearance-in">
            <OutputSizeSummary
              mediaIndex={mediaIndex}
              sizeNote={
                targetSizeInKB != null &&
                (compressedFile?.sizeInBytes ?? 0) >
                  targetSizeInKB * BYTES_PER_KB
                  ? t(
                      mediaFile?.type === 'document'
                        ? 'targetSize.notReachedDocument'
                        : 'targetSize.notReachedImage',
                      { size: formatImageTargetSize(targetSizeInKB) },
                    )
                  : undefined
              }
            />
            <OutputOptions mediaIndex={mediaIndex} />
          </section>
        ) : (
          <section className={cn(['my-4 mb-2', styles.videoMetadata])}>
            <>
              <div>
                <p className=" text-gray-600 dark:text-gray-400">
                  {t('preview.size')}
                </p>
                <span className="block font-black">{mediaSize}</span>
              </div>
              <Divider orientation="vertical" className="h-8" />
            </>
            <>
              <div>
                <p className=" text-gray-600 dark:text-gray-400">
                  {t('batch.extension')}
                </p>
                <span className="block font-black">
                  {mediaExtension ?? '-'}
                </span>
              </div>
              <Divider orientation="vertical" className="h-8" />
            </>

            {videoDuration ? (
              <>
                <div>
                  <p className=" text-gray-600 dark:text-gray-400">
                    {t('batch.duration')}
                  </p>
                  <span className="block font-black">
                    {formatDuration(videoDuration) ?? '-'}
                  </span>
                </div>
                <Divider orientation="vertical" className="h-8" />{' '}
              </>
            ) : null}
            <>
              {mediaFile?.type === 'document' &&
              mediaFile.documentInfoRaw?.pageCount ? (
                <>
                  <div>
                    <p className=" text-gray-600 dark:text-gray-400">
                      {t('documentInfo.pages')}
                    </p>
                    <span className="block font-black">
                      {mediaFile.documentInfoRaw.pageCount}
                    </span>
                  </div>
                  <Divider orientation="vertical" className="h-8" />{' '}
                </>
              ) : dimensions ? (
                <>
                  <div>
                    <p className=" text-gray-600 dark:text-gray-400">
                      {t('batch.dimensions')}
                    </p>
                    <span className="block font-black">
                      {dimensions.width ?? '-'} x {dimensions.height ?? '-'}
                    </span>
                  </div>
                  <Divider orientation="vertical" className="h-8" />{' '}
                </>
              ) : null}
            </>
            <>
              {fps ? (
                <>
                  <div>
                    <p className=" text-gray-600 dark:text-gray-400">
                      {t('preview.fps')}
                    </p>
                    <span className="block font-black">{fps ?? '-'}</span>
                  </div>
                  <Divider orientation="vertical" className="h-8" />{' '}
                </>
              ) : null}
            </>
            <>
              <div>
                <Button
                  onPress={() => {
                    appProxy.state.showMediaInfo = true
                  }}
                  size="sm"
                >
                  {t('preview.viewFullInfo')}
                </Button>
              </div>
            </>
          </section>
        )
      ) : null}
      {showMediaInfo ? (
        <motion.div
          data-tint-overlay=""
          className="absolute right-0 bottom-0 left-0 top-0 w-full h-full z-[10] bg-white1 dark:bg-black1 p-6 rounded-xl"
          {...slideUpTransition}
        >
          <div className="2xl:max-w-[50vw] mx-auto">
            {mediaFile?.type === 'video' ? (
              <VideoInfo
                mediaIndex={mediaIndex}
                onClose={() => {
                  appProxy.state.showMediaInfo = false
                }}
              />
            ) : mediaFile?.type === 'image' ? (
              <ImageInfo
                mediaIndex={mediaIndex}
                onClose={() => {
                  appProxy.state.showMediaInfo = false
                }}
              />
            ) : mediaFile?.type === 'document' ? (
              <DocumentInfo mediaIndex={mediaIndex} />
            ) : null}
          </div>
          <div className="absolute top-4 right-4">
            <Button
              size="sm"
              isIconOnly
              radius="full"
              onPress={() => {
                appProxy.state.showMediaInfo = false
              }}
            >
              <Icon name="cross" />
            </Button>
          </div>
        </motion.div>
      ) : null}
    </motion.div>
  ) : (
    <motion.div
      className="relative w-full h-full flex flex-col justify-center items-center flex-shrink-0"
      initial={{ scale: 0.9 }}
      animate={{ scale: 1 }}
      transition={{ type: 'spring', duration: 0.6 }}
    >
      <div className="relative">
        <div className="block xl:hidden">
          <Ripple
            mainCircleOpacity={0.18}
            mainCircleSize={300}
            className="absolute top-1/2 left-1/2 translate-x-[-50%] translate-y-[-50%]"
          />
        </div>
        <div className="hidden xl:block">
          <Ripple
            mainCircleOpacity={0.2}
            mainCircleSize={380}
            className="absolute top-1/2 left-1/2 translate-x-[-50%] translate-y-[-50%]"
          />
        </div>
        <CircularProgress
          {...((mediaFile?.type !== 'document' && videoDuration == null) ||
          isEstimatingSize ||
          isWaitingForDropZone
            ? { isIndeterminate: true }
            : { value: compressionProgress })}
          classNames={{
            base: 'absolute top-[50%] left-[50%] translate-x-[-50%] translate-y-[-50%]',
            svg: 'w-[480px] h-[480px] hlg:w-[540px] hlg:h-[540px] drop-shadow-md',
            indicator: 'stroke-primary stroke-1',
            track: 'stroke-transparent stroke-1',
            value: 'text-3xl font-semibold text-primary',
          }}
          strokeWidth={2}
          aria-label={t('preview.progress', {
            value: compressionProgress?.toFixed(0) ?? 0,
          })}
        />
        <Image
          alt={t('preview.mediaToCompress')}
          src={thumbnailPath as string}
          className="z-0 w-[400px] h-[400px] min-w-[400px] min-h-[400px] hlg:w-[450px] hlg:h-[450px] hlg:min-w-[450px] hlg:min-h-[450px] object-cover rounded-full flex-shrink-0"
        />
        <div className="flex flex-col justify-center absolute top-1/2 left-1/2  translate-x-[-50%] translate-y-[-50%] z-[11] text-white1">
          <p className=" text-sm mt-10 text-center animate-pulse">
            {isWaitingForDropZone
              ? t('preview.waitingForDropZone')
              : isEstimatingSize
                ? t('preview.estimatingSize')
                : targetSizeRound
                  ? t(
                      targetSizeRound.isWithoutHardwareAcceleration
                        ? 'targetSize.roundWithoutHardwareAcceleration'
                        : 'targetSize.roundDetail',
                      { round: targetSizeRound.round },
                    )
                  : t('preview.processing')}
          </p>
          <p
            className={`text-2xl text-center font-bold my-2 opacity-${
              !isEstimatingSize &&
              !isWaitingForDropZone &&
              compressionProgress &&
              compressionProgress > 0
                ? 1
                : 0
            }`}
          >
            {compressionProgress?.toFixed(2)}%
          </p>
          {/* Its estimated size (compressing to a target size), faded in once known; its line is
              kept so the text above does not move */}
          <div className="h-5">
            <AnimatePresence>
              {estimatedOutputSize && !isEstimatingSize ? (
                <motion.p
                  className="text-center text-sm text-white/80"
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0 }}
                  transition={{ duration: 0.4, ease: 'easeOut' }}
                >
                  {t(
                    estimatedOutputSize.isUpTo
                      ? 'preview.estimatedSizeUpTo'
                      : 'preview.estimatedSize',
                    { size: formatBytes(estimatedOutputSize.sizeInBytes) },
                  )}
                </motion.p>
              ) : null}
            </AnimatePresence>
          </div>
        </div>
        <div className="bg-black/60 z-[10] absolute top-0 right-0 bottom-0 left-0 rounded-full" />
      </div>
    </motion.div>
  )
}

export default React.memo(PreviewSingleMedia)
