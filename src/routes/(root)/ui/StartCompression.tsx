import { core, event } from '@tauri-apps/api'
import { motion } from 'framer-motion'
import { useCallback, useEffect } from 'react'
import { useTranslation } from 'react-i18next'
import { toast } from 'sonner'
import { snapshot, useSnapshot } from 'valtio'

import Button from '@/components/Button'
import ShortcutHint from '@/components/ShortcutHint'
import { useCommandEnterShortcut } from '@/hooks/useCommandEnterShortcut'
import { useCommandKeyHeld } from '@/hooks/useCommandKeyHeld'
import { flushSyncStates } from '@/hooks/useSyncState'
import { settingsStore } from '@/stores/settingsStore'
import { mergeDocuments } from '@/tauri/commands/document'
import { getDropQueue } from '@/tauri/commands/dropQueue'
import { compressMediaBatch } from '@/tauri/commands/media'
import { clearActiveSession } from '@/tauri/commands/session'
import { playCompletionSound } from '@/tauri/commands/sound'
import {
  CustomEvents,
  getBatchResolutionLongerSide,
  isDocumentImageExtension,
  isPdfExtension,
  MediaBatchCompressionResult,
} from '@/types/compression'
import { formatBytes, getOutputFileName } from '@/utils/fs'
import CancelCompression from './CancelCompression'
import PauseCompression from './PauseCompression'
import SaveMedia from './SaveMedia'
import {
  getAudioTargetSizePlan,
  getClipsWarning,
  getDocumentPageOutputs,
  getMediaItemConfig,
  getOutputOptions,
  getQualitySizeEstimate,
  getTargetSizePlan,
  getTargetSizeWarning,
  getVideoClipOutputs,
  type MediaFile,
  waitForDropZone,
} from '../-compression'
import { recordMainWindowHistory } from '../-history'
import {
  autoCopyCompressedMediaToClipboard,
  autoSaveCompressedMedia,
} from '../-save'
import { beginMainSession, syncCompletedMainSession } from '../-session'
import {
  estimateTargetSizeVideos,
  needsQualityEstimate,
} from '../-sizeEstimate'
import { appProxy } from '../-state'

function StartCompression() {
  const { t } = useTranslation()

  // A video missed its target size & is compressed again (see `ffmpeg.rs`): the round is shown on
  // it while it lasts, so the time it takes is understood
  useEffect(() => {
    const unlisten = event.listen<{
      videoId: string
      pass: number
      onCpu: boolean
    }>('target-size-retry', ({ payload }) => {
      const media = appProxy.state.media.find(
        (mediaFile) => mediaFile.id === payload?.videoId,
      )
      if (media?.type === 'video') {
        media.compressionProgress = 0
        media.targetSizeRound = {
          round: payload.pass,
          isWithoutHardwareAcceleration: payload.onCpu,
        }
      }
    })
    return () => {
      unlisten.then((stop) => stop()).catch(() => {})
    }
  }, [])
  const {
    state: {
      selectedMediaIndexForCustomization,
      isCompressing,
      isProcessCompleted,
      isLoadingMediaFiles,
      media,
    },
  } = useSnapshot(appProxy)
  // A target size that cannot be reached (e.g. for a GIF) is fixed before compressing
  const hasInvalidTargetSize = media.some(
    (item) => getTargetSizeWarning(item as MediaFile) != null,
  )
  const hasInvalidClips = media.some(
    (item) => getClipsWarning(item as MediaFile) != null,
  )
  const hasEmptyPageSelection = media.some(
    (item) =>
      item.type === 'document' &&
      item.config.shouldSelectPages &&
      (item.config.selectedPages?.length ?? 0) === 0,
  )
  const hasInvalidSettings =
    hasInvalidTargetSize || hasInvalidClips || hasEmptyPageSelection

  const handleCompression = useCallback(async () => {
    if (appProxy.state.isCompressing) return
    // A number still being typed is entered (inputs take it when they lose focus), & changes not
    // yet saved to the settings (e.g. just before, see `useSyncState`) are saved, so they are used
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur()
      // The value entered reaches `useSyncState` a moment later (valtio notifies after a tick)
      await new Promise((resolve) => setTimeout(resolve, 0))
    }
    flushSyncStates()
    const appSnapshot = snapshot(appProxy)
    if (appSnapshot.state.isCompressing) return

    // Recheck after flushing inputs, including keyboard activation and pending changes.
    if (
      appSnapshot.state.media.some(
        (item) =>
          getTargetSizeWarning(item as MediaFile) != null ||
          getClipsWarning(item as MediaFile) != null ||
          (item.type === 'document' &&
            item.config.shouldSelectPages &&
            (item.config.selectedPages?.length ?? 0) === 0),
      )
    )
      return

    // Resets
    appProxy.clearSnapshots()
    appProxy.state.isBatchCompressionCancelled = false
    appProxy.state.selectedMediaIndexForCustomization = -1
    appProxy.state.showMediaInfo = false
    for (const index in appProxy.state.media) {
      if (appProxy.state.media[index].type === 'video') {
        appProxy.state.media[index].config.isVideoTransformEditMode = false
        appProxy.state.media[index].config.isVideoTrimEditMode = false
        appProxy.state.media[index].config.isVideoWatermarkEditMode = false
      } else if (appProxy.state.media[index].type === 'image') {
        appProxy.state.media[index].config.isImageTransformEditMode = false
        appProxy.state.media[index].config.isImageWatermarkEditMode = false
      }
    }

    appProxy.takeSnapshot('beforeCompressionStarted')

    try {
      appProxy.state.isCompressing = true
      appProxy.state.isBatchPaused = false

      for (const index in appProxy.state.media) {
        if (appProxy.state.media[index].type === 'video') {
          if (
            appProxy.state.media[index]?.config?.shouldTransformVideo &&
            appProxy.state.media[index].config?.transformVideoConfig?.previewUrl
          ) {
            appProxy.state.media[index].thumbnailPath =
              appProxy.state.media[
                index
              ]?.config?.transformVideoConfig?.previewUrl
          }
          appProxy.state.media[index].config.isVideoTransformEditMode = false
          appProxy.state.media[index].targetSizeRound = null
        } else if (appProxy.state.media[index].type === 'image') {
          if (
            appProxy.state.media[index]?.config?.shouldTransformImage &&
            appProxy.state.media[index].config?.transformImageConfig?.previewUrl
          ) {
            appProxy.state.media[index].thumbnailPath =
              appProxy.state.media[
                index
              ]?.config?.transformImageConfig?.previewUrl
          }
          appProxy.state.media[index].config.isImageTransformEditMode = false
          appProxy.state.media[index].config.isImageWatermarkEditMode = false
        }
      }

      const batchId = `${+new Date()}`
      appProxy.state.batchId = batchId
      await beginMainSession(batchId)

      const abortController = new AbortController()
      const unlisten = await event.listen(
        CustomEvents.CancelInProgressCompression,
        () => {
          abortController.abort()
        },
      )

      // A batch resolution applies to every video of a batch without its own custom dimensions
      const batchVideoLongerSide =
        appSnapshot.state.media.length > 1
          ? getBatchResolutionLongerSide(
              appSnapshot.state.commonConfigForBatchCompression.videoConfig
                .batchResolution,
            )
          : null

      // Size of the longer side of a batch's images (from a preset)
      const batchImageLongerSide =
        appSnapshot.state.media.length > 1
          ? (appSnapshot.state.commonConfigForBatchCompression.imageConfig
              .batchLongerSide ?? null)
          : null

      // Cancelling (also while waiting for the drop zone) stops waiting for the compression
      const cancellation = new Promise<never>((_, reject) => {
        abortController.signal.addEventListener('abort', () => {
          unlisten()
          reject('CANCELLED')
        })
      })
      cancellation.catch(() => {})

      // The drop zone finishes the media it is compressing first (it does not start more meanwhile,
      // as this window is compressing)
      const dropZone = await getDropQueue().catch(() => [])
      if (dropZone.some((item) => item.status === 'compressing')) {
        appProxy.state.isWaitingForDropZone = true
        try {
          await Promise.race([
            waitForDropZone(abortController.signal),
            cancellation,
          ])
        } finally {
          appProxy.state.isWaitingForDropZone = false
        }
      }

      // Videos compressed to a size are compressed at their quality settings when those fit, so
      // their size at them is estimated first (when not already)
      const mediaToEstimate = appSnapshot.state.media.filter((v) =>
        needsQualityEstimate(v as MediaFile, batchVideoLongerSide),
      ) as MediaFile[]
      if (mediaToEstimate.length > 0) {
        appProxy.state.isEstimatingSize = true
        try {
          await Promise.race([
            estimateTargetSizeVideos(
              mediaToEstimate,
              batchVideoLongerSide,
              abortController.signal,
            ),
            cancellation,
          ])
        } finally {
          appProxy.state.isEstimatingSize = false
        }
      }
      // The size each video compressed to a target size comes out at, shown while compressing
      for (const index in appProxy.state.media) {
        const item = appProxy.state.media[index]
        if (item.type !== 'video') continue
        const plan = getTargetSizePlan(
          snapshot(item) as MediaFile,
          batchVideoLongerSide,
        )
        const qualitySize = plan
          ? getQualitySizeEstimate(
              snapshot(item) as MediaFile,
              batchVideoLongerSide,
            )
          : null
        const audioPlan = getAudioTargetSizePlan(snapshot(item) as MediaFile)
        item.estimatedOutputSize = audioPlan
          ? { sizeInBytes: audioPlan.sizeInBytes, isUpTo: true }
          : !plan
            ? null
            : plan.fitsAtQuality && qualitySize != null
              ? {
                  sizeInBytes: Math.min(qualitySize, plan.sizeInBytes),
                  isUpTo: false,
                }
              : { sizeInBytes: plan.sizeInBytes, isUpTo: true }
      }

      // Merge PDFs takes whole PDFs: its batch ignores split (page edits still apply first)
      const batchDocumentConfig =
        appSnapshot.state.commonConfigForBatchCompression.documentConfig
      const documentMergePdfs =
        batchDocumentConfig.mergePdfs &&
        !isDocumentImageExtension(batchDocumentConfig.convertToExtension) &&
        appSnapshot.state.media.length >= 2 &&
        appSnapshot.state.media.every(
          (m) => m.type === 'document' && isPdfExtension(m.extension),
        )
      const { results } = (await Promise.race([
        compressMediaBatch(
          batchId,
          appSnapshot.state.media.map((v) =>
            getMediaItemConfig(v as MediaFile, {
              batchVideoLongerSide,
              batchImageLongerSide,
              documentMergePdfs: Boolean(documentMergePdfs),
            }),
          ),
        ),
        cancellation,
      ])) as MediaBatchCompressionResult

      unlisten()

      if (Object.keys(results).length === 0) {
        throw new Error()
      }

      appProxy.state.isCompressing = false
      appProxy.state.isBatchPaused = false
      appProxy.state.isProcessCompleted = true

      for (const index in appProxy.state.media) {
        if (appProxy.state.media[index].type === 'video') {
          const video = appProxy.state.media[index]
          const videoResult = results[video.id!] || null
          const videoOnlyResult =
            videoResult?.mediaType === 'video' ? videoResult : null

          appProxy.state.media[index].isProcessCompleted = true
          const clips = getVideoClipOutputs(videoOnlyResult, video)
          const outputSizeInBytes = clips.length
            ? clips.reduce((sum, clip) => sum + (clip.sizeInBytes ?? 0), 0)
            : videoResult?.fileMetadata?.size
          appProxy.state.media[index].compressedFile = {
            isSuccessful: !(videoResult == null),
            fileName:
              clips[0]?.fileName ??
              videoResult?.fileMetadata?.fileName ??
              video.fileName,
            fileNameToDisplay:
              clips[0]?.fileNameToDisplay ??
              getOutputFileName(
                video.fileName,
                video.extension,
                videoResult?.fileMetadata?.extension,
              ),
            pathRaw: clips[0]?.pathRaw ?? videoResult?.fileMetadata?.path,
            path:
              clips[0]?.path ??
              core.convertFileSrc(videoResult?.fileMetadata?.path ?? ''),
            mimeType: clips[0]?.mimeType ?? videoResult?.fileMetadata?.mimeType,
            sizeInBytes: outputSizeInBytes,
            size: formatBytes(outputSizeInBytes ?? 0),
            extension:
              clips[0]?.extension ?? videoResult?.fileMetadata?.extension,
            clips: clips.length ? clips : undefined,
            ...getOutputOptions(videoResult, video.config?.targetSizeInMB),
          }
        } else if (
          appProxy.state.media[index].type === 'image' ||
          appProxy.state.media[index].type === 'document'
        ) {
          const item = appProxy.state.media[index]
          const itemResult = results[item.id!] || null
          const pageOutputs =
            item.type === 'document'
              ? getDocumentPageOutputs(itemResult, item)
              : []
          const totalSizeInBytes = pageOutputs.length
            ? pageOutputs.reduce((sum, p) => sum + p.sizeInBytes, 0)
            : itemResult?.fileMetadata?.size

          appProxy.state.media[index].isProcessCompleted = true
          appProxy.state.media[index].compressedFile = {
            isSuccessful: !(itemResult == null),
            fileName: itemResult?.fileName ?? item.fileName,
            fileNameToDisplay: getOutputFileName(
              item.fileName,
              item.extension,
              itemResult?.fileMetadata?.extension,
            ),
            pathRaw: itemResult?.fileMetadata?.path,
            path: core.convertFileSrc(itemResult?.fileMetadata?.path ?? ''),
            mimeType: itemResult?.fileMetadata?.mimeType,
            sizeInBytes: totalSizeInBytes,
            size: formatBytes(totalSizeInBytes ?? 0),
            extension: itemResult?.fileMetadata?.extension,
            ...(item.type === 'document' && pageOutputs.length
              ? { pageOutputs }
              : {}),
          }
        }
      }

      // Merge compressed PDFs into a single PDF when Batch Settings -> Merge PDFs is enabled
      // and all items in the batch are PDFs
      if (
        appProxy.state.commonConfigForBatchCompression.documentConfig
          .mergePdfs &&
        !isDocumentImageExtension(
          appProxy.state.commonConfigForBatchCompression.documentConfig
            .convertToExtension,
        ) &&
        appProxy.state.media.length >= 2 &&
        appProxy.state.media.every((m) => m.type === 'document')
      ) {
        const mergeableDocs = appProxy.state.media.filter(
          (m): m is Extract<MediaFile, { type: 'document' }> =>
            m.type === 'document' &&
            Boolean(m.compressedFile?.isSuccessful) &&
            Boolean(m.compressedFile?.pathRaw) &&
            !m.compressedFile?.pageOutputs?.length &&
            (m.compressedFile?.extension?.toLowerCase() ?? 'pdf') === 'pdf',
        )
        if (mergeableDocs.length >= 2) {
          const inputPaths = mergeableDocs
            .map((d) => d.compressedFile?.pathRaw)
            .filter((p): p is string => Boolean(p))
          // The target size applies to the merged PDF itself, not to each file it came from
          const mergeTargetSizeInKB =
            mergeableDocs[0].config.shouldUseTargetSize &&
            !mergeableDocs[0].config.isLossless
              ? (mergeableDocs[0].config.targetSizeInKB ?? 1000)
              : undefined
          const mergedResult = await mergeDocuments(
            inputPaths,
            `${batchId}_merged`,
            mergeTargetSizeInKB,
          )
          const firstDoc = mergeableDocs[0]
          const baseName =
            firstDoc.fileName?.replace(/\.[^.]+$/, '') ?? 'merged'
          const mergedDisplayName = `${baseName}_merged.pdf`
          const totalInputBytes = mergeableDocs.reduce(
            (sum, d) => sum + (d.sizeInBytes ?? 0),
            0,
          )
          const totalPages = mergeableDocs.reduce(
            (sum, d) => sum + (d.documentInfoRaw?.pageCount ?? 0),
            0,
          )
          const mergedItem: MediaFile = {
            ...(structuredClone(snapshot(firstDoc)) as Extract<
              MediaFile,
              { type: 'document' }
            >),
            id: mergedResult.documentId,
            fileName: mergedDisplayName,
            sizeInBytes: totalInputBytes,
            size: formatBytes(totalInputBytes),
            documentInfoRaw: firstDoc.documentInfoRaw
              ? {
                  ...snapshot(firstDoc.documentInfoRaw),
                  pageCount: totalPages,
                }
              : undefined,
            isCompressing: false,
            isProcessCompleted: true,
            compressionProgress: 100,
            compressedFile: {
              isSuccessful: true,
              fileName: mergedResult.fileName,
              fileNameToDisplay: mergedDisplayName,
              pathRaw: mergedResult.fileMetadata?.path ?? mergedResult.filePath,
              path: `${core.convertFileSrc(mergedResult.fileMetadata?.path ?? mergedResult.filePath)}?t=${Date.now()}`,
              mimeType: 'application/pdf',
              sizeInBytes: mergedResult.fileMetadata?.size ?? 0,
              size: formatBytes(mergedResult.fileMetadata?.size ?? 0),
              extension: 'pdf',
              isTargetSizeReached:
                mergedResult.isTargetSizeReached ?? undefined,
            },
          }
          if (mergedItem.type === 'document') {
            // Page edits were applied before the merge: the merged PDF is the final file
            mergedItem.config.shouldSelectPages = false
            mergedItem.config.selectedPages = undefined
            mergedItem.config.pageOrder = undefined
            mergedItem.config.pageRotations = undefined
            mergedItem.config.splitPages = false
          }
          const mergedIds = new Set(mergeableDocs.map((d) => d.id))
          const remaining = appProxy.state.media.filter(
            (m) => !mergedIds.has(m.id),
          )
          appProxy.state.media = [mergedItem, ...remaining]
        }
      }

      // Once for the whole compression (a batch too), when anything was compressed
      if (
        settingsStore.playCompletionSound &&
        appProxy.state.media.some(
          (mediaFile) => mediaFile.compressedFile?.isSuccessful,
        )
      ) {
        playCompletionSound().catch(() => {})
      }

      // Saves right away when a save location is set in Settings (Output -> Save location)
      await autoSaveCompressedMedia()
      // Once saved automatically, so the saved outputs are recorded where they were saved
      recordMainWindowHistory(batchId)
      await autoCopyCompressedMediaToClipboard()
      await syncCompletedMainSession()
    } catch (error) {
      if (error !== 'CANCELLED') {
        toast.error(t('compression.failed'))
        appProxy.timeTravel('beforeCompressionStarted')
        clearActiveSession().catch(() => {})
      }
    }
  }, [t])

  // ⌘+Shift+Enter acts like the Process button (cancelling is handled by CancelCompression)
  const isShortcutEnabled =
    selectedMediaIndexForCustomization < 0 &&
    !isCompressing &&
    !isProcessCompleted &&
    !isLoadingMediaFiles &&
    !hasInvalidSettings
  useCommandEnterShortcut(isShortcutEnabled, handleCompression)
  // Holding ⌘ (Ctrl) reveals the shortcut on the button
  const isCommandKeyHeld = useCommandKeyHeld(isShortcutEnabled)

  // A media of a batch, open on its own after compressing: saved, shown & copied on its own
  if (selectedMediaIndexForCustomization >= 0) {
    return isProcessCompleted ? (
      <div className="mt-4">
        <SaveMedia mediaIndex={selectedMediaIndexForCustomization} />
      </div>
    ) : null
  }

  return selectedMediaIndexForCustomization < 0 ? (
    <div className="mt-4">
      {isCompressing ? (
        // Flex all the way down, so neither button sits on a line of text (which added a few
        // pixels under Cancel, & under Pause in its tooltip's span)
        <div className="flex items-center gap-2">
          <div className="flex flex-1 min-w-0">
            <CancelCompression />
          </div>
          <div className="flex [&>span]:flex">
            <PauseCompression />
          </div>
        </div>
      ) : isProcessCompleted ? (
        <SaveMedia />
      ) : (
        <Button
          as={motion.button}
          onPress={handleCompression}
          fullWidth
          className="w-full"
          color="primary"
          variant="solid"
          isDisabled={isLoadingMediaFiles || hasInvalidSettings}
        >
          {t('compression.process')}
          <ShortcutHint isVisible={isCommandKeyHeld} />
        </Button>
      )}
    </div>
  ) : null
}

export default StartCompression
