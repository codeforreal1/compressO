import { core, event } from '@tauri-apps/api'
import { invoke } from '@tauri-apps/api/core'
import clamp from 'lodash/clamp'
import { memo, useEffect, useRef } from 'react'
import { snapshot, useSnapshot } from 'valtio'

import {
  BatchMediaCompressionProgress,
  BatchMediaIndividualCompressionResult,
  CustomEvents,
} from '@/types/compression'
import { formatBytes, getOutputFileName } from '@/utils/fs'
import { convertDurationToMilliseconds } from '@/utils/string'
import {
  getDocumentPageOutputs,
  getOutputDuration,
  getOutputOptions,
  getVideoClipOutputs,
  MediaFile,
} from '../-compression'
import { appProxy } from '../-state'

async function updateDockProgress() {
  const media = snapshot(appProxy).state.media
  if (media.length === 0) return

  const totalProgress = media.reduce(
    (sum, media) => sum + (media.compressionProgress ?? 0),
    0,
  )
  const batchProgress = totalProgress / media.length

  try {
    await invoke('set_dock_progress', { progress: batchProgress })
  } catch {
    // Silently fail on non-macOS platforms
  }
}

async function clearDockProgress() {
  try {
    await invoke('clear_dock_badge')
  } catch {
    // Silently fail on non-macOS platforms
  }
}

function CompressionProgress() {
  const {
    state: { batchId },
  } = useSnapshot(appProxy)
  const compressionProgressUnlistenRef = useRef<event.UnlistenFn>()
  const individualCompressionResultUnlistenRef = useRef<event.UnlistenFn>()

  useEffect(() => {
    // Batch compression progress
    if (batchId) {
      ;(async () => {
        if (compressionProgressUnlistenRef.current) {
          compressionProgressUnlistenRef.current?.()
        }
        compressionProgressUnlistenRef.current =
          await event.listen<BatchMediaCompressionProgress>(
            CustomEvents.BatchMediaCompressionProgress,
            (evt) => {
              const payload = evt?.payload
              if (batchId === payload?.batchId) {
                const media = snapshot(appProxy).state.media
                const targetMediaIndex = media.findIndex(
                  (v) =>
                    v.id ===
                    (payload.mediaProgress.mediaType === 'video'
                      ? payload.mediaProgress.videoId
                      : payload.mediaProgress.mediaType === 'document'
                        ? payload.mediaProgress.documentId
                        : payload.mediaProgress.imageId),
                )
                if (targetMediaIndex !== -1) {
                  appProxy.state.currentMediaIndex = targetMediaIndex
                  appProxy.state.media[targetMediaIndex].isCompressing = true

                  if (
                    payload.mediaProgress.mediaType === 'video' &&
                    media[targetMediaIndex].type === 'video'
                  ) {
                    // Only the trimmed parts, at the custom speed (see `getOutputDuration`)
                    const videoDurationInMilliseconds = getOutputDuration(
                      media[targetMediaIndex] as MediaFile,
                    )

                    const currentDurationInMilliseconds =
                      convertDurationToMilliseconds(
                        payload.mediaProgress.currentDuration,
                      )

                    if (
                      currentDurationInMilliseconds > 0 &&
                      videoDurationInMilliseconds >=
                        currentDurationInMilliseconds
                    ) {
                      appProxy.state.media[
                        targetMediaIndex
                      ].compressionProgress = clamp(
                        (currentDurationInMilliseconds * 100) /
                          videoDurationInMilliseconds,
                        0,
                        100,
                      )

                      updateDockProgress()
                    }
                  } else if (
                    (payload.mediaProgress.mediaType === 'image' &&
                      media[targetMediaIndex].type === 'image') ||
                    (payload.mediaProgress.mediaType === 'document' &&
                      media[targetMediaIndex].type === 'document')
                  ) {
                    appProxy.state.media[targetMediaIndex].compressionProgress =
                      clamp(payload.mediaProgress.progress, 0, 100)

                    updateDockProgress()
                  }
                }
              }
            },
          )
      })()

      // Individual compression progress
      ;(async () => {
        if (individualCompressionResultUnlistenRef.current) {
          individualCompressionResultUnlistenRef.current?.()
        }
        individualCompressionResultUnlistenRef.current =
          await event.listen<BatchMediaIndividualCompressionResult>(
            CustomEvents.BatchMediaIndividualCompressionCompletion,
            (evt) => {
              const payload = evt?.payload
              if (batchId === payload?.batchId && payload?.result) {
                const media = snapshot(appProxy).state.media
                const targetMediaIndex = media.findIndex(
                  (v) =>
                    v.id ===
                    (payload.result.mediaType === 'video'
                      ? payload.result.videoId
                      : payload.result.mediaType === 'document'
                        ? payload.result.documentId
                        : payload.result.imageId),
                )
                if (targetMediaIndex !== -1) {
                  const fileMetadata = payload.result.fileMetadata
                  const originalMedia = media[targetMediaIndex]

                  appProxy.state.media[targetMediaIndex].isProcessCompleted =
                    true
                  appProxy.state.media[targetMediaIndex].isCompressing = false
                  appProxy.state.media[targetMediaIndex].compressionProgress =
                    100
                  const completedMedia = appProxy.state.media[targetMediaIndex]
                  if (completedMedia.type === 'video') {
                    completedMedia.targetSizeRound = null
                  }
                  const clips =
                    originalMedia.type === 'video' &&
                    payload.result.mediaType === 'video'
                      ? getVideoClipOutputs(payload.result, originalMedia)
                      : []
                  const pageOutputs =
                    originalMedia.type === 'document' &&
                    payload.result.mediaType === 'document'
                      ? getDocumentPageOutputs(payload.result, originalMedia)
                      : []
                  const outputSizeInBytes = clips.length
                    ? clips.reduce(
                        (sum, clip) => sum + (clip.sizeInBytes ?? 0),
                        0,
                      )
                    : pageOutputs.length
                      ? pageOutputs.reduce(
                          (sum, page) => sum + (page.sizeInBytes ?? 0),
                          0,
                        )
                      : fileMetadata?.size
                  const lateFile = {
                    isSuccessful: true,
                    fileName: clips[0]?.fileName ?? fileMetadata?.fileName,
                    // This event can arrive after the final results, so it must name the file the
                    // same way (after the original, not the generated output file name)
                    fileNameToDisplay:
                      clips[0]?.fileNameToDisplay ??
                      getOutputFileName(
                        originalMedia.fileName,
                        originalMedia.extension,
                        fileMetadata?.extension,
                      ),
                    pathRaw: clips[0]?.pathRaw ?? fileMetadata?.path,
                    path:
                      clips[0]?.path ??
                      core.convertFileSrc(fileMetadata?.path ?? ''),
                    mimeType: clips[0]?.mimeType ?? fileMetadata?.extension,
                    extension: clips[0]?.extension ?? fileMetadata?.extension,
                    size: formatBytes(outputSizeInBytes ?? 0),
                    sizeInBytes: outputSizeInBytes,
                    clips: clips.length ? clips : undefined,
                    pageOutputs: pageOutputs.length ? pageOutputs : undefined,
                    ...getOutputOptions(
                      payload.result,
                      originalMedia.type === 'video'
                        ? originalMedia.config?.targetSizeInMB
                        : null,
                    ),
                  }
                  // Arriving after the final results, it keeps what they set since (e.g. its entry
                  // in the history, where it was saved, another output chosen)
                  const existingFile =
                    snapshot(appProxy).state.media[targetMediaIndex]
                      .compressedFile
                  appProxy.state.media[targetMediaIndex].compressedFile =
                    existingFile?.isSuccessful
                      ? { ...lateFile, ...existingFile }
                      : lateFile
                  if (appProxy.state.media.length > 1) {
                    appProxy.takeSnapshot('batchCompressionStep')
                  }

                  const allMediaCompleted = snapshot(
                    appProxy,
                  ).state?.media?.every((v) => v.isProcessCompleted)
                  if (allMediaCompleted) {
                    clearDockProgress()
                  } else {
                    updateDockProgress()
                  }
                }
              }
            },
          )
      })()
    }
    return () => {
      compressionProgressUnlistenRef.current?.()
      individualCompressionResultUnlistenRef.current?.()
    }
  }, [batchId])

  useEffect(() => {
    return () => {
      if (!snapshot(appProxy).state.isCompressing) {
        clearDockProgress()
      }
    }
  }, [])

  return null
}

export default memo(CompressionProgress)
