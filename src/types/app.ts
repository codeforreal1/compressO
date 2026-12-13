import { DateValue } from '@internationalized/date'
import { TimelineAction } from '@xzdarcy/timeline-engine'

import {
  AudioChannelConfig,
  AudioStream,
  BatchResolution,
  Chapter,
  ContainerInfo,
  CropAspectRatio,
  DocumentBasicInfo,
  DocumentOutputExtension,
  ExifInfo,
  extensions,
  ImageBasicInfo,
  ImageColorInfo,
  ImageDimensions,
  MediaTransformHistory,
  MediaTransforms,
  PortableTransform,
  SubtitleStream,
  SvgConfig,
  VideoStream,
} from '@/types/compression'
import type {
  ImageDynamicRangeConfig,
  ImageDynamicRangeInfo,
} from '@/types/imageDynamicRange'
import type {
  VideoDynamicRangeConfig,
  VideoDynamicRangeInfo,
} from '@/types/videoDynamicRange'

export type MediaMetadataConfig = {
  title?: string | null
  artist?: string | null
  album?: string | null
  year?: string | null
  comment?: string | null
  description?: string | null
  synopsis?: string | null
  genre?: string | null
  copyright?: string | null
  creationTime?: string | null
  creationTimeRaw?: DateValue | null
  shouldEnableCreationTime?: boolean
}

export type AudioConfig = {
  volume: number
  audioChannelConfig?: AudioChannelConfig | null
  bitrate?: number | null
  audioCodec?: string | null
  selectedAudioTracks?: readonly number[] | null
  /**
   * Audio files attached to the video, from its beginning (see
   * `VideoConfig.externalAudioTracks`)
   */
  externalAudioPaths?: readonly string[] | null
}

/** An audio file attached to a video, played from the video's beginning */
export type ExternalAudioTrack = {
  path: string
  fileName?: string | null
  /** Its length, in seconds */
  duration?: number | null
}

export type SubtitleConfig = {
  subtitlePath: string | null
  language: string
  title?: string
  fileName: string | null
}

export type SubtitlesConfig = {
  subtitles: SubtitleConfig[]
  shouldEnableSubtitles?: boolean
  preserveExistingSubtitles?: boolean
  title?: string | null
}

export type WatermarkDynamicMode =
  | 'randomJump'
  | 'bounce'
  | 'cornerHop'
  | 'pulse'

export type WatermarkBounds = {
  /** Normalized left edge (0..1 of video width) */
  x: number
  /** Normalized top edge (0..1 of video height) */
  y: number
  /** Normalized boundary width (0.1..1 of video width) */
  width: number
  /** Normalized boundary height (0.1..1 of video height) */
  height: number
}

export type VideoWatermarkConfig = {
  /** Path to the selected watermark image file */
  imagePath: string | null
  /** Normalized horizontal position (0..1 of output video width, left edge) */
  x: number
  /** Normalized vertical position (0..1 of output video height, top edge) */
  y: number
  /** Normalized width relative to output video width (0.05..1) */
  width: number
  /** Opacity percentage (0..100) */
  opacity: number
  /** Saturation percentage (0..200; 0 = black & white, 100 = original) */
  saturation: number
  /** Whether the watermark moves/appears dynamically over time */
  isDynamic?: boolean
  /** Dynamic movement/appearance pattern */
  dynamicMode?: WatermarkDynamicMode
  /** Seconds between jumps/hops/pulses for interval-based modes */
  dynamicInterval?: number
  /** Speed multiplier for bounce mode */
  dynamicSpeed?: number
  /** Seed for deterministic random path */
  dynamicSeed?: number
  /** Whether dynamic playback starts at the center of the frame */
  dynamicStartFromCenter?: boolean
  /** Optional source-video time ranges (`TimelineAction[]`) where the watermark appears */
  timeRanges?: readonly TimelineAction[]
  /** Optional normalized region (`{ x, y, width, height }`) constraining dynamic watermark movement */
  dynamicBounds?: WatermarkBounds | null
}

export type VideoConfig = {
  convertToExtension:
    | keyof typeof extensions.video
    | keyof typeof extensions.audio
    | '-'
  shouldDisableCompression: boolean
  audioConfig: AudioConfig
  quality?: number | null
  /**
   * Compressed to a file size instead of a quality (see `utils/targetSize.ts`): the resolution &
   * frame rate chosen are then upper limits, lowered to fit
   */
  shouldUseTargetSize?: boolean
  /** The size, in MB */
  targetSizeInMB?: number | null
  shouldEnableCustomDimensions?: boolean
  customDimensions?: [number, number]
  /** Resolution for all videos of a batch (set on the batch config only) */
  batchResolution?: BatchResolution
  shouldEnableCustomFPS?: boolean
  customFPS?: number
  shouldEnableCustomVideoCodec?: boolean
  customVideoCodec?: string
  shouldTransformVideo?: boolean
  transformVideoConfig?: {
    transforms: MediaTransforms
    transformHistory: MediaTransformHistory[]
    previewUrl?: string
    /** Shape the crop is locked to in the editor (`null` for a free crop) */
    aspectRatio?: CropAspectRatio | null
    /** Set by a preset, until it is changed in the editor */
    isFromPreset?: boolean
  }
  isVideoTransformEditMode?: boolean
  shouldWatermarkVideo?: boolean
  watermarkVideoConfig?: VideoWatermarkConfig | null
  isVideoWatermarkEditMode?: boolean
  shouldTrimVideo?: boolean
  trimConfig?: TimelineAction[]
  isVideoTrimEditMode?: boolean
  shouldStripMetadata?: boolean
  metadataConfig?: MediaMetadataConfig | null
  customThumbnailPath?: string | null
  shouldEnableCustomThumbnail?: boolean
  shouldEnableCustomChannel?: boolean
  shouldEnableCustomBitrate?: boolean
  shouldEnableCustomAudioCodec?: boolean
  shouldEnableAudioTrackSelection?: boolean
  selectedAudioTracks?: number[]
  /** Audio files attached to the video, starting at its beginning */
  externalAudioTracks?: ExternalAudioTrack[] | null
  /** Split the compressed video into clips of `clipLengthInSeconds` (video output only) */
  shouldEnableClips?: boolean
  /** How clips are chosen: by their length, or by how many there are */
  clipsMode?: 'time' | 'count'
  clipLengthInSeconds?: number
  /** Number of equal clips when `clipsMode` is `count` */
  clipCount?: number
  subtitlesConfig?: SubtitlesConfig | null
  shouldEnableCustomSpeed?: boolean
  customSpeed?: number | null
  /** HDR Boost or Remove HDR, applied only to the videos it matches (see `videoDynamicRange.ts`) */
  dynamicRange?: VideoDynamicRangeConfig
  /**
   * Transforms of all videos of a batch (set on the batch config only, by a preset); each video's
   * own crop is computed from its size
   */
  batchTransform?: PortableTransform | null
  /** Video preset the settings come from (see `src/types/preset.ts`) */
  presetId?: string
  /** Preset settings that could not be applied to this video (e.g. audio without an audio track) */
  presetSkippedFields?: string[]
}

export type VideoClipOutput = {
  /** 1-based, in the order of the clips */
  index: number
  startSeconds: number
  endSeconds: number
  fileName: string
  fileNameToDisplay?: string | null
  pathRaw: string
  path: string
  mimeType?: string | null
  sizeInBytes?: number | null
  size?: string | null
  extension?: string | null
  isSaving?: boolean
  isSaved?: boolean
  savedPath?: string
  /** Its entry in the history (see `-history.ts`), updated when it is saved */
  historyId?: string
}

export type Video = {
  id: string | null
  /**
   * An audio file (MP3, WAV, ...): compressed like a video without a picture, with only the
   * settings that apply to audio (format, quality, trim, speed, audio, metadata)
   */
  isAudioFile?: boolean
  pathRaw?: string | null
  path?: string | null
  /** Folder relative to the dropped folder (e.g. `Vacation/Day1`), mirrored when batch saving */
  relativeDir?: string
  fileName?: string | null
  mimeType?: string | null
  sizeInBytes?: number | null
  size?: string | null
  extension?: null | string
  thumbnailPathRaw?: string | null
  thumbnailPath?: string | null
  /** Inspection of the original source, for its dynamic range setting */
  dynamicRangeInfo?: VideoDynamicRangeInfo
  videoDuration?: number | null
  /**
   * While compressing to a target size: the size it comes out at, about its estimate at the quality
   * settings when those fit, or else up to the target size
   */
  estimatedOutputSize?: { sizeInBytes: number; isUpTo: boolean } | null
  /**
   * While compressing to a target size & compressed again to get closer to it: the round it is in
   * (2 for the second), & whether this round is without hardware acceleration
   */
  targetSizeRound?: {
    round: number
    isWithoutHardwareAcceleration: boolean
  } | null
  isCompressing?: boolean
  isProcessCompleted?: boolean
  /** Currently viewed 1-based page in `PdfViewer` (ephemeral UI state) */
  currentPreviewPage?: number
  /** One-shot request to scroll `PdfViewer` to a 1-based page (ephemeral UI state) */
  jumpToPageRequest?: { page: number; seq: number } | null
  /** One-shot request to preview dynamic watermark playback from the start (ephemeral UI state) */
  watermarkPreviewSeq?: number
  compressedFile?: {
    isSuccessful?: boolean
    pathRaw?: string | null
    path?: string | null
    fileName?: string | null
    fileNameToDisplay?: string | null
    mimeType?: string | null
    sizeInBytes?: number | null
    size?: string | null
    extension?: null | string
    isSaving?: boolean
    isSaved?: boolean
    savedPath?: string
    /** The original was moved to the Trash when saved ("Replace original files") */
    replacedOriginal?: boolean
    /** Its entry in the history (see `-history.ts`), updated when it is saved */
    historyId?: string
    /**
     * Compressed to a target size: every output made for it (by size, the one used among them),
     * any of which can be used instead (see `chooseOutputOption`)
     */
    options?: readonly { pathRaw: string; sizeInBytes: number }[] | null
    /**
     * Another of `options`, looked at while this output is saved: shown in its place, & saved
     * instead only with "Replace saved file" (see `previewOutputOption`)
     */
    previewOption?: { pathRaw: string; sizeInBytes: number } | null
    targetSizeInBytes?: number | null
    /** The clips of a video split into clips, each saved on its own */
    clips?: readonly VideoClipOutput[] | null
  } | null
  compressionProgress?: number
  config: VideoConfig
  isConfigDirty?: boolean
  dimensions?: { width: number; height: number }
  fps?: number
  previewMode?: 'video' | 'image'
  previewVideoFrameUrl?: string | null
  videoInfoRaw?: {
    containerInfo?: ContainerInfo
    videoStreams?: VideoStream[]
    audioStreams?: AudioStream[]
    subtitleStreams?: SubtitleStream[]
    chapters?: Chapter[]
  }
}

export type ImageConfig = {
  dynamicRange?: ImageDynamicRangeConfig
  convertToExtension: keyof typeof extensions.image | '-'
  isLossless: boolean
  quality: number
  /** Compressed to fit within `targetSizeInKB` instead of at `quality` (see `imageTargetSize.ts`) */
  shouldUseTargetSize?: boolean
  targetSizeInKB?: number
  shouldStripMetadata: boolean
  metadataConfig?: MediaMetadataConfig | null
  svgScaleFactor?: number
  svgConfig?: SvgConfig
  shouldEnableAdvancedSvgSetting?: boolean
  shouldEnableCustomDimensions?: boolean
  customDimensions?: [number, number]
  shouldTransformImage?: boolean
  transformImageConfig?: {
    transforms: MediaTransforms
    transformHistory: MediaTransformHistory[]
    previewUrl?: string
    /** Shape the crop is locked to in the editor (`null` for a free crop) */
    aspectRatio?: CropAspectRatio | null
    /** Set by a preset, until it is changed in the editor */
    isFromPreset?: boolean
  }
  isImageTransformEditMode?: boolean
  shouldWatermarkImage?: boolean
  watermarkImageConfig?: VideoWatermarkConfig | null
  isImageWatermarkEditMode?: boolean
  /**
   * Size of the longer side all images of a batch are resized to (set on the batch config only, by a
   * preset). Images with their own custom dimensions keep those; smaller images are upscaled.
   */
  batchLongerSide?: number | null
  /**
   * Transforms of all images of a batch (set on the batch config only, by a preset); each image's
   * own crop is computed from its size
   */
  batchTransform?: PortableTransform | null
  /** Image preset the settings come from (see `src/types/preset.ts`) */
  presetId?: string
  /** Preset settings that could not be applied to this image (e.g. the format of a GIF) */
  presetSkippedFields?: string[]
}

export type Image = {
  /** Inspection of the original source; never overwritten by an output preview. */
  dynamicRangeInfo?: ImageDynamicRangeInfo
  id: string | null
  pathRaw?: string | null
  path?: string | null
  /** Folder relative to the dropped folder (e.g. `Vacation/Day1`), mirrored when batch saving */
  relativeDir?: string
  fileName?: string | null
  mimeType?: string | null
  sizeInBytes?: number | null
  size?: string | null
  extension?: null | string
  thumbnailPathRaw?: string | null
  thumbnailPath?: string | null
  isCompressing?: boolean
  isProcessCompleted?: boolean
  /** Currently viewed 1-based page in `PdfViewer` (ephemeral UI state) */
  currentPreviewPage?: number
  /** One-shot request to scroll `PdfViewer` to a 1-based page (ephemeral UI state) */
  jumpToPageRequest?: { page: number; seq: number } | null
  /** One-shot request to preview dynamic watermark playback from the start (ephemeral UI state) */
  watermarkPreviewSeq?: number
  compressedFile?: {
    isSuccessful?: boolean
    pathRaw?: string | null
    path?: string | null
    fileName?: string | null
    fileNameToDisplay?: string | null
    mimeType?: string | null
    sizeInBytes?: number | null
    size?: string | null
    extension?: null | string
    isSaving?: boolean
    isSaved?: boolean
    savedPath?: string
    /** The original was moved to the Trash when saved ("Replace original files") */
    replacedOriginal?: boolean
    /** Its entry in the history (see `-history.ts`), updated when it is saved */
    historyId?: string
    /** Videos only: the clips a video was split into */
    clips?: readonly VideoClipOutput[] | null
  } | null
  compressionProgress?: number
  config: ImageConfig
  isConfigDirty?: boolean
  dimensions?: { width: number; height: number }
  imageInfoRaw?: {
    basicInfo?: ImageBasicInfo
    dimensions?: ImageDimensions
    colorInfo?: ImageColorInfo
    exifInfo?: ExifInfo
  }
}

export type DocumentMetadataConfig = {
  title?: string
  author?: string
  subject?: string
  keywords?: string
}

export type DocumentConfig = {
  convertToExtension: DocumentOutputExtension
  isLossless: boolean
  quality: number
  /** Target DPI for embedded images (`null` keeps original resolution) */
  imageDpi: number | null
  /** Convert embedded color images to grayscale */
  grayscale?: boolean
  /** Compressed to fit within `targetSizeInKB` instead of at `quality` */
  shouldUseTargetSize?: boolean
  targetSizeInKB?: number
  shouldStripMetadata: boolean
  stripAnnotations?: boolean
  stripBookmarks?: boolean
  stripThumbnails?: boolean
  metadata?: DocumentMetadataConfig
  shouldSelectPages?: boolean
  /** 1-based list of selected pages when `shouldSelectPages` is enabled */
  selectedPages?: number[]
  /** Full 1-based page order when user reorders pages via drag-and-drop */
  pageOrder?: number[]
  /** Per-page clockwise rotation deltas (90 | 180 | 270) keyed by 1-based original page number */
  pageRotations?: Record<number, number>
  /** Split each selected page into its own PDF file */
  splitPages?: boolean
  /** Merge all PDFs in a batch into a single PDF */
  mergePdfs?: boolean
  /** Document preset the settings come from (see `src/types/preset.ts`) */
  presetId?: string
  presetSkippedFields?: string[]
}

export type DocumentPageOutputItem = {
  index: number
  originalPage: number
  pathRaw: string
  path: string
  thumbnailPath?: string | null
  fileName: string
  sizeInBytes: number
  size: string
  isSaving?: boolean
  isSaved?: boolean
  savedPath?: string
}

export type DocumentFile = {
  id: string | null
  pathRaw?: string | null
  path?: string | null
  /** Folder relative to the dropped folder (e.g. `Vacation/Day1`), mirrored when batch saving */
  relativeDir?: string
  fileName?: string | null
  mimeType?: string | null
  sizeInBytes?: number | null
  size?: string | null
  extension?: null | string
  thumbnailPathRaw?: string | null
  thumbnailPath?: string | null
  isCompressing?: boolean
  isProcessCompleted?: boolean
  /** Currently viewed 1-based page in `PdfViewer` (ephemeral UI state) */
  currentPreviewPage?: number
  /** One-shot request to scroll `PdfViewer` to a 1-based page (ephemeral UI state) */
  jumpToPageRequest?: { page: number; seq: number } | null
  /** One-shot request to preview dynamic watermark playback from the start (ephemeral UI state) */
  watermarkPreviewSeq?: number
  compressedFile?: {
    isSuccessful?: boolean
    pathRaw?: string | null
    path?: string | null
    fileName?: string | null
    fileNameToDisplay?: string | null
    mimeType?: string | null
    sizeInBytes?: number | null
    size?: string | null
    extension?: null | string
    isSaving?: boolean
    isSaved?: boolean
    savedPath?: string
    replacedOriginal?: boolean
    historyId?: string
    isTargetSizeReached?: boolean
    pageOutputs?: DocumentPageOutputItem[]
  } | null
  compressionProgress?: number
  config: DocumentConfig
  isConfigDirty?: boolean
  dimensions?: { width: number; height: number }
  documentInfoRaw?: DocumentBasicInfo
}

export type MediaTab = 'all' | 'videos' | 'images' | 'audio' | 'documents'

export type App = {
  activeTab: MediaTab
  batchId?: string
  media: (
    | (Video & { type: 'video' })
    | (Image & { type: 'image' })
    | (DocumentFile & { type: 'document' })
  )[]
  isLoadingMediaFiles: boolean
  totalSelectedMediaCount: number
  /** Media is being added to an existing selection (see `addMedia`) */
  isAppendingMedia: boolean
  /** A clip is open in the read-only clip preview */
  isPreviewingClip?: boolean
  /** The compression waits for the drop zone to finish the media it is compressing (macOS) */
  isWaitingForDropZone?: boolean
  /** Before compressing to a target size, the size at the quality settings is estimated */
  isEstimatingSize?: boolean
  /** A batch is paused: the media being compressed finishes, the next waits until resumed */
  isBatchPaused?: boolean
  currentMediaIndex: number
  isCompressing: boolean
  totalProgress: number
  isProcessCompleted: boolean
  isBatchCompressionCancelled: boolean
  isSaving: boolean
  isSaved: boolean
  savedPath?: string
  selectedMediaIndexForCustomization: number
  commonConfigForBatchCompression: {
    videoConfig: VideoConfig
    imageConfig: ImageConfig
    /** Settings of the batch's audio files (see `Video.isAudioFile`), apart from its videos' */
    audioFileConfig: VideoConfig
    documentConfig: DocumentConfig
  }
  showMediaInfo?: boolean
}
