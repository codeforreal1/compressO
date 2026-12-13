import { core } from '@tauri-apps/api'
import { TimelineAction } from '@xzdarcy/timeline-engine'
import { proxy } from 'valtio'

import { t } from '@/i18n'
import { settingsStore } from '@/stores/settingsStore'
import { getDropQueue } from '@/tauri/commands/dropQueue'
import {
  DocumentFile,
  DocumentPageOutputItem,
  Image,
  MediaMetadataConfig,
  Video,
  VideoClipOutput,
} from '@/types/app'
import {
  type DocumentCompressionConfig,
  getAudioFileOutputExtension,
  ImageCompressionConfig,
  type ImageTargetSize,
  isAudioExtension,
  isDocumentImageExtension,
  type MediaCompressionResult,
  MediaItem,
  MediaTransformHistory,
  VideoCompressionConfig,
  VideoCompressionResult,
  VideoTrimSegment,
} from '@/types/compression'
import { getAudioBitrateForQuality } from '@/utils/audio'
import {
  planAudioTargetSize,
  supportsAudioTargetSize,
} from '@/utils/audioTargetSize'
import { formatBytes } from '@/utils/fs'
import {
  getImageDynamicRangeOperation,
  isHdrJpegOutput,
  isHdrPngOutput,
} from '@/utils/imageDynamicRange'
import {
  BYTES_PER_KB,
  DEFAULT_IMAGE_TARGET_SIZE_IN_KB,
  supportsImageTargetSize,
} from '@/utils/imageTargetSize'
import {
  BYTES_PER_MB,
  planTargetSize,
  type TargetSizePlan,
} from '@/utils/targetSize'
import {
  getLongerSideDimensions,
  getTransformedDimensions,
} from '@/utils/video'

/**
 * Resolves once the drop zone (macOS menu bar) is not compressing any media, so only one compression
 * runs at a time: the main window's compression waits for the drop zone's current media, while the
 * drop zone waits for the main window's compression before its next media (see `-queue.ts`)
 */
export async function waitForDropZone(signal: AbortSignal) {
  while (!signal.aborted) {
    const items = await getDropQueue().catch(() => [])
    if (!items.some((item) => item.status === 'compressing')) return
    await new Promise((resolve) => setTimeout(resolve, 500))
  }
}

/**
 * Hardware acceleration settings chosen for one media instead of the app's (Settings -> General),
 * e.g. on the command line
 */
export type AccelerationSettings = {
  useHardwareAcceleration: boolean
  retryTargetSizeOnCpu: boolean
  cpuThreads?: number | null
}

export type MediaFile =
  | (Video & { type: 'video'; acceleration?: AccelerationSettings })
  | (Image & { type: 'image'; acceleration?: AccelerationSettings })
  | (DocumentFile & { type: 'document'; acceleration?: AccelerationSettings })

/** The hardware acceleration settings a media is compressed with: its own, or the app's */
export function getAccelerationSettings(media: {
  acceleration?: AccelerationSettings
}): AccelerationSettings {
  return (
    media.acceleration ?? {
      useHardwareAcceleration: settingsStore.useHardwareAcceleration,
      retryTargetSizeOnCpu: settingsStore.retryTargetSizeOnCpu,
    }
  )
}

/**
 * Which lane a media is compressed in: one video, one audio & one image at a time (see
 * `compress_media_batch`), by its output, so a video saved as audio is in the audio lane
 */
export function getCompressionLane(
  media: Pick<MediaFile, 'type' | 'config'>,
): 'video' | 'audio' | 'image' | 'document' {
  if (media.type === 'image') return 'image'
  if (media.type === 'document') return 'document'
  return isAudioExtension(media.config?.convertToExtension) ? 'audio' : 'video'
}

/**
 * How long a video's output is, in milliseconds, which its progress is measured against (ffmpeg
 * reports how much of the output is written): only the trimmed parts, faster or slower with a
 * custom speed (as sent in `getMediaItemConfig`, clamped like the backend). A GIF is converted from
 * an intermediate video, so it is encoded twice. Used by the main window & the menu bar's queue.
 */
export function getOutputDuration(media: MediaFile) {
  if (media.type !== 'video') return 0
  const trimConfig = media.config?.trimConfig ?? []
  let duration =
    (media.config?.shouldTrimVideo && trimConfig.length
      ? trimConfig.reduce(
          (total, part) =>
            total + (part.end >= part.start ? part.end - part.start : 0),
          0,
        )
      : (media.videoDuration ?? 0)) * 1000
  const speed = media.config?.customSpeed
  if (media.config?.shouldEnableCustomSpeed && speed && speed !== 1) {
    duration /= Math.min(Math.max(speed, 0.25), 4)
  }
  if (media.config?.convertToExtension === 'gif') duration *= 2
  return duration
}

/**
 * The estimated sizes of videos at their quality settings, in bytes, by `getQualityEstimateKey`
 * (see `-sizeEstimate.ts`): shown under the quality, and used by target sizes (`getTargetSizePlan`)
 */
export const qualitySizeEstimates = proxy<{ sizes: Record<string, number> }>({
  sizes: {},
})

/**
 * What a video's estimated size at its quality settings depends on (the settings sent to the
 * backend, & whether the graphics card is used), or `null` when it is not estimated: lossless,
 * GIFs, audio, & before its duration is known
 */
export function getQualityEstimateKey(
  media: MediaFile,
  batchVideoLongerSide: number | null,
) {
  if (
    media.type !== 'video' ||
    media.isAudioFile ||
    !media.videoDuration ||
    media.config?.shouldDisableCompression ||
    media.config?.convertToExtension === 'gif' ||
    isAudioExtension(media.config?.convertToExtension)
  ) {
    return null
  }
  const { videoConfig } = getQualityMediaItemConfig(media, batchVideoLongerSide)
  if (!videoConfig) return null
  const { videoId: _videoId, ...settings } = videoConfig
  return JSON.stringify({
    ...settings,
    useHardwareAcceleration:
      getAccelerationSettings(media).useHardwareAcceleration,
  })
}

/** What a video is compressed with by quality (its target size turned off) */
export function getQualityMediaItemConfig(
  media: MediaFile,
  batchVideoLongerSide: number | null,
) {
  return getMediaItemConfig(
    {
      ...media,
      config: { ...media.config, shouldUseTargetSize: false },
    } as MediaFile,
    { batchVideoLongerSide, batchImageLongerSide: null },
  )
}

/** A video's estimated size at its quality settings in bytes, once estimated */
export function getQualitySizeEstimate(
  media: MediaFile,
  batchVideoLongerSide: number | null,
): number | null {
  const key = getQualityEstimateKey(media, batchVideoLongerSide)
  return key ? (qualitySizeEstimates.sizes[key] ?? null) : null
}

/**
 * How a video fits in its target size (see `utils/targetSize.ts`), or `null` when it is compressed
 * by quality: without a target size, for GIFs & extracted audio, and before its duration & size are
 * known. The resolution & frame rate chosen are upper limits.
 * - `batchVideoLongerSide`: the batch's resolution, also an upper limit (`null` outside a batch)
 */
export function getTargetSizePlan(
  media: MediaFile,
  batchVideoLongerSide: number | null,
): TargetSizePlan | null {
  if (media.type !== 'video' || media.isAudioFile) return null
  const config = media.config
  if (
    !config?.shouldUseTargetSize ||
    !config.targetSizeInMB ||
    config.convertToExtension === 'gif' ||
    isAudioExtension(config.convertToExtension) ||
    !media.videoDuration ||
    !media.dimensions?.width ||
    !media.dimensions?.height
  ) {
    return null
  }

  const transformedDimensions = getTransformedDimensions(
    media.dimensions,
    config.shouldTransformVideo
      ? config.transformVideoConfig?.transformHistory
      : null,
  )
  const batchDimensions = getLongerSideDimensions(
    transformedDimensions,
    batchVideoLongerSide,
  )
  const dimensions =
    config.shouldEnableCustomDimensions && config.customDimensions
      ? {
          width: config.customDimensions[0],
          height: config.customDimensions[1],
        }
      : batchDimensions
        ? { width: batchDimensions[0], height: batchDimensions[1] }
        : transformedDimensions

  const volume = config.audioConfig?.volume ?? 100
  const knownAudioTracks = media.videoInfoRaw?.audioStreams?.length
  const externalAudioTrackCount = config.externalAudioTracks?.length ?? 0
  const audioTrackCount =
    volume === 0
      ? 0
      : (config.shouldEnableAudioTrackSelection && config.selectedAudioTracks
          ? config.selectedAudioTracks.length
          : // Unknown until the audio tracks are read: one is assumed, to keep room for it
            (knownAudioTracks ?? (externalAudioTrackCount > 0 ? 0 : 1))) +
        externalAudioTrackCount

  const videoCodec =
    config.shouldEnableCustomVideoCodec &&
    config.customVideoCodec &&
    config.customVideoCodec !== '-'
      ? config.customVideoCodec
      : (config.convertToExtension === '-'
            ? media.extension
            : config.convertToExtension) === 'webm'
        ? 'libvpx-vp9'
        : null

  return planTargetSize({
    targetSizeInMB: config.targetSizeInMB,
    durationInSeconds: getOutputDuration(media) / 1000,
    dimensions,
    fps:
      config.shouldEnableCustomFPS && config.customFPS
        ? Math.min(config.customFPS, media.fps ?? config.customFPS)
        : (media.fps ?? null),
    sourceSizeInBytes: media.sizeInBytes ?? null,
    sourceDurationInSeconds: media.videoDuration,
    audioTrackCount,
    audioBitrate:
      config.shouldEnableCustomBitrate && config.audioConfig?.bitrate
        ? config.audioConfig.bitrate
        : null,
    videoCodec,
    qualitySizeInBytes: getQualitySizeEstimate(media, batchVideoLongerSide),
  })
}

/** Audio files and audio extracted from video share the same duration budget. */
export function getAudioTargetSizePlan(media: MediaFile) {
  if (media.type !== 'video' || !media.config?.shouldUseTargetSize) return null
  const extension = media.isAudioFile
    ? getAudioFileOutputExtension(
        media.config.convertToExtension === '-'
          ? media.extension
          : media.config.convertToExtension,
      )
    : media.config.convertToExtension
  const selectedTrack = media.config.shouldEnableAudioTrackSelection
    ? (media.config.selectedAudioTracks?.[0] ?? 0)
    : 0
  const stream = media.videoInfoRaw?.audioStreams?.[selectedTrack]
  const layout = media.config.audioConfig?.audioChannelConfig?.channelLayout
  return planAudioTargetSize({
    targetSizeInMB: media.config.targetSizeInMB ?? 10,
    durationInSeconds: getOutputDuration(media) / 1000,
    extension,
    sampleRate: Number(stream?.sampleRate) || undefined,
    channels: layout === 'mono' ? 1 : Number(stream?.channels) || undefined,
    codec: media.config.shouldEnableCustomAudioCodec
      ? media.config.audioConfig?.audioCodec
      : null,
  })
}

/** How many clips a video of `durationInSeconds` makes with `lengthInSeconds` clips */
export function getClipCount(
  durationInSeconds: number,
  lengthInSeconds: number,
) {
  if (!(lengthInSeconds > 0) || lengthInSeconds >= durationInSeconds) return 0
  let count = Math.ceil(durationInSeconds / lengthInSeconds)
  // Container timing can leave a few milliseconds over: they stay in the last clip
  if (count > 2 && durationInSeconds - (count - 1) * lengthInSeconds < 1) {
    count--
  }
  return count
}

/** Why a video's clips cannot be made (`null` when they can, or when clips are off) */
export function getClipsWarning(media: MediaFile) {
  if (
    media.type !== 'video' ||
    media.isAudioFile ||
    !media.config?.shouldEnableClips
  ) {
    return null
  }
  const outputExtension =
    media.config.convertToExtension === '-'
      ? media.extension
      : media.config.convertToExtension
  // Clips are only made for video files: an audio output is left as it is; a GIF has no video
  // stream to split, so clips must be turned off
  if (isAudioExtension(outputExtension)) {
    return null
  }
  if (outputExtension === 'gif') {
    return 'clips.notAvailable' as const
  }
  const durationInSeconds = getOutputDuration(media) / 1000
  if (!durationInSeconds) {
    return 'clips.durationUnknown' as const
  }
  if ((media.config.clipsMode ?? 'count') === 'count') {
    const count = media.config.clipCount ?? 2
    if (!Number.isInteger(count) || count < 2) {
      return 'clips.invalidCount' as const
    }
    // Each clip must be at least 1 second long
    if (count > Math.floor(durationInSeconds)) {
      return 'clips.tooMany' as const
    }
    return null
  }
  const lengthInSeconds = media.config.clipLengthInSeconds ?? 60
  if (lengthInSeconds < 1) {
    return 'clips.invalidLength' as const
  }
  if (lengthInSeconds >= durationInSeconds) {
    return 'clips.tooLong' as const
  }
  return null
}

/** Shared validation for inline feedback, Process, keyboard shortcuts and the queue. */
export function getAudioTargetSizeWarning(media: MediaFile) {
  if (
    media.type !== 'video' ||
    !media.config.shouldUseTargetSize ||
    (!media.isAudioFile && !isAudioExtension(media.config.convertToExtension))
  )
    return null
  const extension =
    media.config.convertToExtension === '-'
      ? getAudioFileOutputExtension(media.extension)
      : media.config.convertToExtension
  if (
    !supportsAudioTargetSize(
      extension,
      media.config.shouldEnableCustomAudioCodec
        ? media.config.audioConfig?.audioCodec
        : null,
    )
  ) {
    return 'targetSize.audioLossless' as const
  }
  const plan = getAudioTargetSizePlan(media)
  if (!plan) return 'targetSize.audioDurationMissing' as const
  return plan.isTooSmall ? ('targetSize.audioTooSmall' as const) : null
}

/**
 * Why a media cannot be compressed to its target size (`null` when it can, or when it is
 * compressed by quality): shown under its target size, which cannot be changed then (except for
 * an audio size that is too small), & compressing does not start until it is fixed
 */
export function getTargetSizeWarning(media: MediaFile) {
  if (!media.config?.shouldUseTargetSize) return null
  if (media.type === 'document') return null
  if (media.type === 'image') {
    return supportsImageTargetSize(
      media.extension,
      media.config.convertToExtension,
    )
      ? null
      : ('targetSize.notForSvgOrGif' as const)
  }
  if (media.config.convertToExtension === 'gif') {
    return 'targetSize.notForGif' as const
  }
  return getAudioTargetSizeWarning(media)
}

/**
 * The size an image is resized to: its custom dimensions, or the size of a batch (from a preset)
 * for images without their own (`null` to keep its size). SVGs are resized with the SVG scale
 * factor instead.
 */
function getImageOutputDimensions(
  v: Image,
  batchImageLongerSide: number | null,
): [number, number] | null {
  if (v.config?.shouldEnableCustomDimensions && v.config.customDimensions) {
    return [v.config.customDimensions[0], v.config.customDimensions[1]]
  }
  if (
    !v.dimensions?.width ||
    v.extension === 'svg' ||
    v.config.convertToExtension === 'svg'
  ) {
    return null
  }
  return getLongerSideDimensions(
    getTransformedDimensions(
      v.dimensions,
      v.config?.shouldTransformImage
        ? v.config.transformImageConfig?.transformHistory
        : null,
    ),
    batchImageLongerSide,
  )
}

/**
 * The size an image is compressed to fit within (see `utils/imageTargetSize.ts`), with the size it
 * has before it is lowered to fit: the size it is resized to, or its size after its transforms
 */
function getImageTargetSize(
  v: Image,
  batchImageLongerSide: number | null,
): ImageTargetSize | null {
  if (
    !v.config?.shouldUseTargetSize ||
    !supportsImageTargetSize(v.extension, v.config.convertToExtension)
  ) {
    return null
  }
  const outputDimensions = getImageOutputDimensions(v, batchImageLongerSide)
  const transformedDimensions = v.dimensions?.width
    ? getTransformedDimensions(
        v.dimensions,
        v.config.shouldTransformImage
          ? v.config.transformImageConfig?.transformHistory
          : null,
      )
    : null
  return {
    sizeInBytes: Math.round(
      (v.config.targetSizeInKB ?? DEFAULT_IMAGE_TARGET_SIZE_IN_KB) *
        BYTES_PER_KB,
    ),
    dimensions:
      outputDimensions ??
      (transformedDimensions?.width && transformedDimensions.height
        ? [transformedDimensions.width, transformedDimensions.height]
        : null),
  }
}

/**
 * What the backend compresses a media with (`compress_media_batch`), from its settings. Used by the
 * main window & the menu bar's queue.
 * - `batchVideoLongerSide` / `batchImageLongerSide`: the batch's resolution, for media without
 *   their own dimensions (`null` outside a batch)
 */
export function getMediaItemConfig(
  v: MediaFile,
  {
    batchVideoLongerSide,
    batchImageLongerSide,
    documentMergePdfs = false,
  }: {
    batchVideoLongerSide: number | null
    batchImageLongerSide: number | null
    /** The batch's PDFs are merged: split is ignored, as the merge takes whole PDFs */
    documentMergePdfs?: boolean
  },
): MediaItem {
  if (v.type === 'video' && v.isAudioFile) {
    v = getAudioFileForCompression(v)
  }
  // Compressed to a size: its bitrate, & the resolution & frame rate lowered to fit, unless its
  // quality settings already fit (then they are used, & the bitrate only when larger after all)
  const targetPlan = getTargetSizePlan(v, batchVideoLongerSide)
  const sizePlan = targetPlan?.fitsAtQuality ? null : targetPlan
  const audioPlan = getAudioTargetSizePlan(v)
  const audioWarning = getAudioTargetSizeWarning(v)
  if (audioWarning) throw new Error(t(audioWarning))
  const imageOutput =
    v.type === 'image'
      ? (v.config.convertToExtension === '-'
          ? v.extension
          : v.config.convertToExtension)!
      : ''
  const imageOperation =
    v.type === 'image'
      ? getImageDynamicRangeOperation(
          v.config.dynamicRange,
          v.dynamicRangeInfo,
          imageOutput,
        )
      : null
  const imageIsLossless =
    v.type === 'image' &&
    ((v.config.isLossless &&
      !isHdrJpegOutput(imageOutput, imageOperation, v.dynamicRangeInfo)) ||
      isHdrPngOutput(imageOutput, imageOperation, v.dynamicRangeInfo))
  const clipsDurationSeconds =
    v.type === 'video'
      ? (v.config?.clipsMode ?? 'count') === 'count'
        ? getOutputDuration(v) /
          1000 /
          Math.max(2, Math.floor(v.config.clipCount ?? 2))
        : (v.config?.clipLengthInSeconds ?? 60)
      : 0
  // One file per split page: a single target size cannot cover them, so they are quality-only.
  // Merge PDFs ignores split: the PDFs are merged whole (page edits still apply first)
  const isSplitOutput =
    v.type === 'document' &&
    !documentMergePdfs &&
    Boolean(v.config.shouldSelectPages && v.config.splitPages) &&
    !isDocumentImageExtension(v.config.convertToExtension)

  return {
    videoConfig:
      v.type === 'video'
        ? ({
            videoId: v.id!,
            videoPath: v.pathRaw!,
            convertToExtension: (v.config?.convertToExtension === '-'
              ? v.extension
              : v.config.convertToExtension)!,
            // The backend compresses (CRF from the quality) when a preset is set, and keeps
            // the source codec otherwise (lossless)
            presetName:
              targetPlan || audioPlan || !v.config?.shouldDisableCompression
                ? 'ironclad'
                : null,
            quality:
              targetPlan || audioPlan || !v.config?.shouldDisableCompression
                ? (v.config?.quality as number)
                : 101,
            audioConfig: {
              volume: v.config?.audioConfig?.volume ?? 100,
              audioChannelConfig:
                (v.config?.audioConfig?.volume ?? 100) !== 0
                  ? (v.config?.audioConfig?.audioChannelConfig ?? null)
                  : null,
              bitrate:
                (v.config?.audioConfig?.volume ?? 100) !== 0
                  ? (audioPlan?.bitrate ??
                    sizePlan?.audioBitrate ??
                    v.config?.audioConfig?.bitrate ??
                    null)
                  : null,
              audioCodec:
                v.config?.shouldEnableCustomAudioCodec &&
                v.config.audioConfig?.audioCodec !== '-'
                  ? (v.config?.audioConfig?.audioCodec ?? null)
                  : null,
              selectedAudioTracks:
                v.config?.shouldEnableAudioTrackSelection &&
                (v.config?.audioConfig?.volume ?? 100) !== 0
                  ? (v.config?.selectedAudioTracks ?? null)
                  : null,
              externalAudioPaths:
                v.config?.externalAudioTracks
                  ?.map((track) => track.path)
                  .filter((path) => path.length > 0) ?? null,
            },
            dimensions: sizePlan?.isResolutionLowered
              ? sizePlan.dimensions
              : v.config?.shouldEnableCustomDimensions &&
                  v.config.customDimensions
                ? ([
                    Math.round(v.config.customDimensions[0]),
                    Math.round(v.config.customDimensions[1]),
                  ] as [number, number])
                : v.dimensions
                  ? getLongerSideDimensions(
                      getTransformedDimensions(
                        v.dimensions,
                        v.config?.shouldTransformVideo
                          ? v.config.transformVideoConfig?.transformHistory
                          : null,
                      ),
                      batchVideoLongerSide,
                    )
                  : null,

            speed:
              v.config?.shouldEnableCustomSpeed && v.config.customSpeed !== 1
                ? v.config.customSpeed
                : null,
            clips:
              v.config?.shouldEnableClips &&
              (v.config?.convertToExtension === '-'
                ? v.extension
                : v.config?.convertToExtension) !== 'gif' &&
              !isAudioExtension(
                v.config?.convertToExtension === '-'
                  ? v.extension
                  : v.config?.convertToExtension,
              )
                ? {
                    durationSeconds: clipsDurationSeconds,
                  }
                : null,
            fps: sizePlan?.fps
              ? sizePlan.fps.toString()
              : v.config?.shouldEnableCustomFPS
                ? v.config.customFPS?.toString?.()
                : null,
            targetSize: audioPlan
              ? {
                  sizeInBytes: audioPlan.sizeInBytes,
                  audioBitrate: audioPlan.bitrate,
                  videoBitrate: 0,
                  retryOnCpu: false,
                  qualityFirst: false,
                }
              : targetPlan
                ? {
                    sizeInBytes: targetPlan.sizeInBytes,
                    videoBitrate: targetPlan.videoBitrate,
                    retryOnCpu:
                      getAccelerationSettings(v).useHardwareAcceleration &&
                      getAccelerationSettings(v).retryTargetSizeOnCpu,
                    qualityFirst: targetPlan.fitsAtQuality,
                  }
                : null,
            videoCodec:
              v.config?.shouldEnableCustomVideoCodec &&
              v.config?.customVideoCodec !== '-'
                ? v.config.customVideoCodec
                : null,
            transformHistory: v.config?.shouldTransformVideo
              ? ((v.config.transformVideoConfig?.transformHistory ??
                  []) as MediaTransformHistory[])
              : null,
            watermark:
              v.config?.shouldWatermarkVideo &&
              v.config?.watermarkVideoConfig?.imagePath?.length &&
              !isAudioExtension(
                v.config?.convertToExtension === '-'
                  ? v.extension
                  : v.config?.convertToExtension,
              )
                ? {
                    imagePath: v.config.watermarkVideoConfig.imagePath,
                    x: v.config.watermarkVideoConfig.x,
                    y: v.config.watermarkVideoConfig.y,
                    width: v.config.watermarkVideoConfig.width,
                    opacity: v.config.watermarkVideoConfig.opacity,
                    saturation: v.config.watermarkVideoConfig.saturation,
                    isDynamic: Boolean(v.config.watermarkVideoConfig.isDynamic),
                    dynamicMode:
                      v.config.watermarkVideoConfig.dynamicMode ?? 'randomJump',
                    dynamicInterval:
                      v.config.watermarkVideoConfig.dynamicInterval ?? 3,
                    dynamicSpeed:
                      v.config.watermarkVideoConfig.dynamicSpeed ?? 1,
                    dynamicSeed: v.config.watermarkVideoConfig.dynamicSeed ?? 1,
                    dynamicStartFromCenter:
                      v.config.watermarkVideoConfig.dynamicStartFromCenter ??
                      true,
                    dynamicBounds:
                      v.config.watermarkVideoConfig.isDynamic &&
                      v.config.watermarkVideoConfig.dynamicBounds
                        ? {
                            x: v.config.watermarkVideoConfig.dynamicBounds.x,
                            y: v.config.watermarkVideoConfig.dynamicBounds.y,
                            width:
                              v.config.watermarkVideoConfig.dynamicBounds.width,
                            height:
                              v.config.watermarkVideoConfig.dynamicBounds
                                .height,
                          }
                        : null,
                    timeRanges:
                      v.config.shouldTrimVideo &&
                      v.config.watermarkVideoConfig.timeRanges?.length
                        ? v.config.watermarkVideoConfig.timeRanges
                            .filter((a) => a.end > a.start)
                            .map(
                              (action): VideoTrimSegment => ({
                                start: action.start,
                                end: action.end,
                              }),
                            )
                        : null,
                  }
                : null,
            stripMetadata: v.config?.shouldStripMetadata,
            metadataConfig:
              !v.config?.shouldStripMetadata && v.config?.metadataConfig
                ? Object.entries(
                    v.config?.metadataConfig as MediaMetadataConfig,
                  ).reduce(
                    (a, [key, value]: [string, any]) => {
                      a[key] = value?.length > 0 ? value : null
                      return a
                    },
                    {} as Record<string, string>,
                  )
                : null,
            customThumbnailPath:
              v.config?.shouldEnableCustomThumbnail &&
              v.config?.customThumbnailPath?.length
                ? v.config.customThumbnailPath
                : null,
            trimSegments:
              v.config?.shouldTrimVideo && Array.isArray(v.config?.trimConfig)
                ? (v.config.trimConfig
                    .filter((a) => a.end >= a.start)
                    .map(
                      (action: TimelineAction): VideoTrimSegment => ({
                        start: action.start,
                        end: action.end,
                      }),
                    ) as VideoTrimSegment[])
                : null,
            subtitlesConfig:
              (v.config?.subtitlesConfig?.shouldEnableSubtitles &&
                v.config?.subtitlesConfig?.subtitles?.length > 0) ||
              v.config?.subtitlesConfig?.preserveExistingSubtitles === true
                ? {
                    subtitles:
                      v.config.subtitlesConfig?.subtitles?.map((s) => ({
                        subtitlePath: s.subtitlePath ?? null,
                        language: s.language || 'eng',
                        fileName: s.fileName ?? null,
                        title: s.title,
                      })) ?? [],
                    shouldEnableSubtitles:
                      v.config.subtitlesConfig.shouldEnableSubtitles ?? false,
                    preserveExistingSubtitles:
                      v.config.subtitlesConfig.preserveExistingSubtitles,
                  }
                : null,
            // The backend applies it only when it matches the source & its output
            dynamicRange: v.isAudioFile
              ? null
              : (v.config?.dynamicRange ?? null),
            useHardwareAcceleration:
              v.acceleration?.useHardwareAcceleration ?? null,
            cpuThreads: v.acceleration?.cpuThreads ?? null,
          } satisfies VideoCompressionConfig)
        : undefined,
    imageConfig:
      v.type === 'image'
        ? ({
            dynamicRange: imageOperation,
            imageId: v.id!,
            convertToExtension: imageOutput,
            imagePath: v.pathRaw!,
            isLossless: imageIsLossless,
            quality: imageIsLossless ? 100 : (v.config.quality ?? 100),
            stripMetadata: v.config.shouldStripMetadata,
            svgScaleFactor: v.config.svgScaleFactor ?? null,
            svgConfig: v.config?.shouldEnableAdvancedSvgSetting
              ? (v.config.svgConfig ?? null)
              : null,
            dimensions: getImageOutputDimensions(v, batchImageLongerSide),
            transformHistory: v.config?.shouldTransformImage
              ? (v.config.transformImageConfig?.transformHistory as
                  | MediaTransformHistory[]
                  | null)
              : null,
            watermark:
              v.config?.shouldWatermarkImage &&
              v.config?.watermarkImageConfig?.imagePath?.length &&
              imageOutput !== 'svg'
                ? {
                    imagePath: v.config.watermarkImageConfig.imagePath,
                    x: v.config.watermarkImageConfig.x,
                    y: v.config.watermarkImageConfig.y,
                    width: v.config.watermarkImageConfig.width,
                    opacity: v.config.watermarkImageConfig.opacity,
                    saturation: v.config.watermarkImageConfig.saturation,
                    isDynamic: false,
                  }
                : null,
            targetSize: getImageTargetSize(v, batchImageLongerSide),
          } satisfies ImageCompressionConfig)
        : undefined,
    documentConfig:
      v.type === 'document'
        ? ({
            documentId: v.id!,
            documentPath: v.pathRaw!,
            convertToExtension: (v.config.convertToExtension === '-'
              ? (v.extension ?? 'pdf')
              : v.config.convertToExtension)!,
            isLossless: v.config.isLossless,
            quality: v.config.isLossless ? 100 : (v.config.quality ?? 50),
            imageDpi:
              v.config.shouldUseTargetSize && !v.config.isLossless
                ? null
                : (v.config.imageDpi ?? null),
            grayscale: Boolean(v.config.grayscale),
            stripMetadata: v.config.shouldStripMetadata,
            stripAnnotations: Boolean(v.config.stripAnnotations),
            stripBookmarks: Boolean(v.config.stripBookmarks),
            stripThumbnails: Boolean(v.config.stripThumbnails),
            metadata:
              !v.config.shouldStripMetadata && v.config.metadata
                ? {
                    title: v.config.metadata.title || undefined,
                    author: v.config.metadata.author || undefined,
                    subject: v.config.metadata.subject || undefined,
                    keywords: v.config.metadata.keywords || undefined,
                  }
                : null,
            selectedPages: (() => {
              if (!v.config.shouldSelectPages || !v.documentInfoRaw?.pageCount)
                return null
              const total = v.documentInfoRaw.pageCount
              const order =
                v.config.pageOrder && v.config.pageOrder.length === total
                  ? v.config.pageOrder
                  : Array.from({ length: total }, (_, i) => i + 1)
              const selectedSet = new Set(v.config.selectedPages ?? order)
              const orderedSelected = order.filter((p) => selectedSet.has(p))
              const isIdentity =
                orderedSelected.length === total &&
                orderedSelected.every((p, idx) => p === idx + 1)
              return isIdentity ? null : orderedSelected
            })(),
            pageRotations:
              v.config.shouldSelectPages &&
              v.config.pageRotations &&
              Object.keys(v.config.pageRotations).length > 0
                ? Object.fromEntries(
                    Object.entries(v.config.pageRotations).filter(
                      ([, deg]) => ((deg % 360) + 360) % 360 !== 0,
                    ),
                  )
                : null,
            splitPages: isSplitOutput,
            targetSize:
              v.config.shouldUseTargetSize &&
              !v.config.isLossless &&
              !isSplitOutput
                ? {
                    sizeInBytes: Math.round(
                      (v.config.targetSizeInKB ?? 1000) * BYTES_PER_KB,
                    ),
                  }
                : null,
          } satisfies DocumentCompressionConfig)
        : undefined,
  }
}

/**
 * An audio file as it is compressed: written in an audio format, without the settings of videos,
 * at the bitrate of its Quality (unless a bitrate is chosen)
 */
function getAudioFileForCompression(
  audioFile: MediaFile & { type: 'video' },
): MediaFile & { type: 'video' } {
  const { config } = audioFile
  return {
    ...audioFile,
    dimensions: undefined,
    config: {
      ...config,
      convertToExtension: isAudioExtension(config.convertToExtension)
        ? config.convertToExtension
        : getAudioFileOutputExtension(audioFile.extension),
      shouldDisableCompression: false,
      shouldEnableCustomDimensions: false,
      shouldEnableCustomFPS: false,
      shouldEnableCustomVideoCodec: false,
      shouldTransformVideo: false,
      shouldWatermarkVideo: false,
      shouldEnableCustomThumbnail: false,
      subtitlesConfig: null,
      audioConfig: {
        ...config.audioConfig,
        bitrate:
          config.shouldEnableCustomBitrate && config.audioConfig?.bitrate
            ? config.audioConfig.bitrate
            : getAudioBitrateForQuality(config.quality),
      },
    },
  }
}

/**
 * The clips of a video split into clips, as shown & saved: named after the original video
 * (`Original - Clip 1.mp4`), with their own paths & sizes
 */
export function getDocumentPageOutputs(
  result: MediaCompressionResult | null,
  doc: { fileName?: string | null },
): DocumentPageOutputItem[] {
  if (!result || result.mediaType !== 'document' || !result.pageOutputs?.length)
    return []
  const baseName = doc.fileName?.replace(/\.[^.]+$/, '') ?? 'page'
  const cacheBust = Date.now()
  return result.pageOutputs.map((page) => {
    const metadata = page.fileMetadata
    const ext = metadata?.extension
    const rawPath = metadata?.path ?? page.filePath
    const sizeInBytes = metadata?.size ?? 0
    return {
      index: page.index,
      originalPage: page.originalPage,
      pathRaw: rawPath,
      path: `${core.convertFileSrc(rawPath)}?t=${cacheBust}`,
      thumbnailPath: page.thumbnailPath
        ? `${core.convertFileSrc(page.thumbnailPath)}?t=${cacheBust}`
        : null,
      fileName: `${baseName}_page_${page.originalPage}${ext ? `.${ext}` : ''}`,
      sizeInBytes,
      size: formatBytes(sizeInBytes),
    }
  })
}

export function getVideoClipOutputs(
  result: VideoCompressionResult | null,
  video: { fileName?: string | null },
): VideoClipOutput[] {
  if (!result?.clips?.length) return []
  const originalName = video.fileName?.replace(/\.[^.]+$/, '') ?? ''
  return result.clips.map((clip) => {
    const metadata = clip.fileMetadata
    const extension = metadata?.extension
    const clipName = t('clips.clipName', { number: clip.index })
    const fileNameToDisplay = `${originalName ? `${originalName} - ` : ''}${clipName}${
      extension ? `.${extension}` : ''
    }`
    return {
      index: clip.index,
      startSeconds: clip.startSeconds,
      endSeconds: clip.endSeconds,
      fileName: metadata?.fileName ?? clip.fileName,
      fileNameToDisplay,
      pathRaw: metadata?.path ?? clip.filePath,
      path: core.convertFileSrc(metadata?.path ?? clip.filePath),
      mimeType: metadata?.mimeType,
      sizeInBytes: metadata?.size,
      size: formatBytes(metadata?.size ?? 0),
      extension,
    }
  })
}

/**
 * A video compressed to a target size with more than one output (each attempt): all of them, by
 * size, to choose from after compressing (see `OutputOptions`). Used by
 * the final results & by each media's completion (which can arrive after them).
 */
export function getOutputOptions(
  result: MediaCompressionResult | null,
  targetSizeInMB: number | null | undefined,
) {
  const otherOutputs =
    result?.mediaType === 'video' ? (result.otherOutputs ?? []) : []
  if (!result?.fileMetadata?.path || otherOutputs.length === 0) return {}
  return {
    options: [
      {
        pathRaw: result.fileMetadata.path,
        sizeInBytes: result.fileMetadata.size,
      },
      ...otherOutputs.map((output) => ({
        pathRaw: output.filePath,
        sizeInBytes: output.size,
      })),
    ].sort((a, b) => a.sizeInBytes - b.sizeInBytes),
    targetSizeInBytes: targetSizeInMB
      ? Math.floor(targetSizeInMB * BYTES_PER_MB)
      : null,
  }
}
