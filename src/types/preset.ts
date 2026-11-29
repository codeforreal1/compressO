import type { SaveLocation } from '@/stores/settingsStore'
import type {
  AudioConfig,
  DocumentConfig,
  ImageConfig,
  VideoConfig,
} from './app'
import type { PortableTransform } from './compression'

/**
 * Settings of a video that a preset holds: only those that apply to any video. Settings tied to a
 * single file (trim, crop, subtitles, custom thumbnail, audio tracks, metadata values) are never
 * part of a preset. The resolution is held as `resolution` (see `VideoPresetSettings`).
 */
export const videoPresetFields = [
  'convertToExtension',
  'shouldDisableCompression',
  'quality',
  'shouldUseTargetSize',
  'targetSizeInMB',
  'shouldEnableCustomVideoCodec',
  'customVideoCodec',
  'shouldEnableCustomFPS',
  'customFPS',
  'shouldEnableCustomSpeed',
  'customSpeed',
  'shouldStripMetadata',
  'shouldEnableCustomAudioCodec',
  'shouldEnableCustomChannel',
  'shouldEnableCustomBitrate',
  'audioConfig',
  'dynamicRange',
  'shouldEnableClips',
  'clipsMode',
  'clipLengthInSeconds',
  'clipCount',
] as const satisfies readonly (keyof VideoConfig)[]

export type VideoPresetField = (typeof videoPresetFields)[number]

export type VideoPresetSettings = Omit<
  Pick<VideoConfig, VideoPresetField>,
  'audioConfig'
> & {
  audioConfig: Pick<
    AudioConfig,
    'volume' | 'audioCodec' | 'audioChannelConfig' | 'bitrate'
  >
  /**
   * Size of the longer side videos are resized to, keeping their aspect ratio: the width of a
   * landscape video, the height of a portrait one (e.g. 1920 gives 1920x1080 or 1080x1920);
   * `null` keeps the original size. Smaller videos are upscaled. Taken from the custom dimensions of
   * a video, or from the resolution of a batch.
   */
  resolution: number | null
  /** Rotation, flips & crop shape; a free crop is not part of presets */
  transform: PortableTransform | null
}

/** Any setting of a video preset, including the resolution */
export type VideoPresetKey = keyof VideoPresetSettings

/**
 * Settings of an image that a preset holds (transforms are per file). The resolution is held as
 * `resolution` (see `ImagePresetSettings`).
 */
export const imagePresetFields = [
  'dynamicRange',
  'convertToExtension',
  'isLossless',
  'quality',
  'shouldUseTargetSize',
  'targetSizeInKB',
  'shouldStripMetadata',
  'svgScaleFactor',
  'shouldEnableAdvancedSvgSetting',
  'svgConfig',
] as const satisfies readonly (keyof ImageConfig)[]

export type ImagePresetField = (typeof imagePresetFields)[number]

export type ImagePresetSettings = Pick<ImageConfig, ImagePresetField> & {
  /** Size of the longer side images are resized to (see `VideoPresetSettings['resolution']`) */
  resolution: number | null
  /** See `VideoPresetSettings['transform']` */
  transform: PortableTransform | null
}

/** Any setting of an image preset, including the resolution */
export type ImagePresetKey = keyof ImagePresetSettings

/**
 * Settings of an audio file that a preset holds (see `Video.isAudioFile`): the format, quality,
 * speed & audio settings of a video preset, without those of the picture. Trim & metadata values
 * are per file.
 */
export const audioFilePresetFields = [
  'shouldUseTargetSize',
  'targetSizeInMB',
  'convertToExtension',
  'quality',
  'shouldEnableCustomSpeed',
  'customSpeed',
  'shouldStripMetadata',
  'shouldEnableCustomAudioCodec',
  'shouldEnableCustomChannel',
  'shouldEnableCustomBitrate',
  'audioConfig',
] as const satisfies readonly (keyof VideoConfig)[]

export type AudioPresetField = (typeof audioFilePresetFields)[number]

export type AudioPresetSettings = Omit<
  Pick<VideoConfig, AudioPresetField>,
  'audioConfig'
> & {
  audioConfig: Pick<
    AudioConfig,
    'volume' | 'audioCodec' | 'audioChannelConfig' | 'bitrate'
  >
}

export type AudioPresetKey = keyof AudioPresetSettings

/** Settings of a document that a preset holds */
export const documentPresetFields = [
  'convertToExtension',
  'isLossless',
  'quality',
  'imageDpi',
  'grayscale',
  'shouldUseTargetSize',
  'targetSizeInKB',
  'shouldStripMetadata',
  'stripAnnotations',
  'stripBookmarks',
  'stripThumbnails',
] as const satisfies readonly (keyof DocumentConfig)[]

export type DocumentPresetField = (typeof documentPresetFields)[number]

export type DocumentPresetSettings = Pick<DocumentConfig, DocumentPresetField>

export type DocumentPresetKey = keyof DocumentPresetSettings

/**
 * Where a preset's outputs are saved, & their file name template. A preset without one
 * follows the Standard preset, whose output is the one of Settings -> Output (see `getPresetOutput`).
 */
export type PresetOutput = {
  saveLocation: SaveLocation
  /** Folder used when `saveLocation` is `fixedFolder` */
  saveFolder: string | null
  /**
   * Naming template for saved files (without extension), e.g. `compressO-{name}` or
   * `{name}_compressed`. Empty keeps the original names.
   */
  fileNameTemplate: string
  /** Legacy prefix kept in sync for backward compatibility with older stored presets & CLI */
  filePrefix: string
}

export type VideoPreset = {
  id: string
  name: string
  mediaType: 'video'
  settings: VideoPresetSettings
  /** Its own output, or `null`/missing to follow the Standard preset's */
  output?: PresetOutput | null
  revision?: number
  updatedAt?: string
}

export type ImagePreset = {
  id: string
  name: string
  mediaType: 'image'
  settings: ImagePresetSettings
  /** See `VideoPreset['output']` */
  output?: PresetOutput | null
  revision?: number
  updatedAt?: string
}

export type AudioPreset = {
  id: string
  name: string
  mediaType: 'audio'
  settings: AudioPresetSettings
  /** See `VideoPreset['output']` */
  output?: PresetOutput | null
  revision?: number
  updatedAt?: string
}

export type DocumentPreset = {
  id: string
  name: string
  mediaType: 'document'
  settings: DocumentPresetSettings
  /** See `VideoPreset['output']` */
  output?: PresetOutput | null
  revision?: number
  updatedAt?: string
}

export type Preset = VideoPreset | ImagePreset | AudioPreset | DocumentPreset

export type PresetMediaType = Preset['mediaType']

/** The built-in preset of each media type: the default settings, which cannot be changed */
export const STANDARD_PRESET_ID = 'standard'

/** A choice of preset that follows the default one (starred in Settings -> Presets) */
export const DEFAULT_PRESET_CHOICE = 'default'
