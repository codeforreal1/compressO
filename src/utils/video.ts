import { invoke } from '@tauri-apps/api/core'

import * as constants from '@/constants'
import { MediaTransformHistory } from '@/types/compression'
import { getPlatform } from './fs'
import { getRotatedSize } from './transform'

/**
 * Whether videos (and extracted audio) are played in the app. Always on macOS & Windows. On Linux
 * they are played through a local server, only started with video previews on (Settings ->
 * General); the setting is read once, when the app starts, so a change applies after a restart.
 */
export const isVideoPreviewAvailable =
  !getPlatform().isLinux ||
  localStorage.getItem(constants.enableVideoPreviews) === 'true'

const MACOS_VIDEO_CONTAINERS = new Set(['mp4', 'mov', 'm4v', 'webm'])
const WINDOWS_VIDEO_CONTAINERS = new Set(['mp4', 'webm', 'mkv', 'mov', 'm4v'])
const LINUX_VIDEO_CONTAINERS = new Set(['mp4', 'm4v', 'webm', 'mov'])

const MACOS_AUDIO_CONTAINERS = new Set([
  'mp3',
  'm4a',
  'wav',
  'aac',
  'aiff',
  'aif',
  'flac',
  'caf',
])
const CHROMIUM_LINUX_AUDIO_CONTAINERS = new Set([
  'mp3',
  'm4a',
  'wav',
  'aac',
  'ogg',
  'opus',
  'flac',
])

const MACOS_VIDEO_CODECS = new Set(['h264', 'hevc', 'vp9', 'av1', 'prores'])
const WINDOWS_VIDEO_CODECS = new Set(['h264', 'hevc', 'vp9', 'vp8', 'av1'])
const LINUX_VIDEO_CODECS = new Set(['h264', 'hevc', 'vp9', 'vp8', 'av1'])

export type VideoPreviewCheckInput = {
  extension?: string | null
  videoCodec?: string | null
  audioCodec?: string | null
  isAudioFile?: boolean
}

/**
 * Early compatibility check before mounting `<VideoPlayer>`: rejects containers and video codecs
 * that the current OS WebView cannot natively decode (e.g. `.mkv`/`.avi` on macOS WKWebView or
 * Linux WebKitGTK, or legacy codecs like `mpeg2video`/`wmv3`/`vc1`). Files that pass this check
 * still have `<VideoPlayer>`'s `onError` fallback as a runtime safety net.
 */
export function canPreviewVideoInWebview({
  extension,
  videoCodec,
  audioCodec,
  isAudioFile,
}: VideoPreviewCheckInput): boolean {
  if (!isVideoPreviewAvailable) return false

  const platform = getPlatform()
  const ext = extension?.trim().replace(/^\./, '').toLowerCase()
  const vCodec = videoCodec?.trim().toLowerCase()
  const aCodec = audioCodec?.trim().toLowerCase()

  if (isAudioFile) {
    if (ext) {
      const allowedAudio = platform.isMacOS
        ? MACOS_AUDIO_CONTAINERS
        : CHROMIUM_LINUX_AUDIO_CONTAINERS
      if (!allowedAudio.has(ext)) return false
    }
    if (
      aCodec &&
      (aCodec.startsWith('wma') || aCodec === 'dts' || aCodec === 'truehd')
    ) {
      return false
    }
    return true
  }

  if (ext) {
    const allowedContainers = platform.isMacOS
      ? MACOS_VIDEO_CONTAINERS
      : platform.isWindows
        ? WINDOWS_VIDEO_CONTAINERS
        : LINUX_VIDEO_CONTAINERS
    if (!allowedContainers.has(ext)) return false
  }

  if (vCodec) {
    const allowedCodecs = platform.isMacOS
      ? MACOS_VIDEO_CODECS
      : platform.isWindows
        ? WINDOWS_VIDEO_CODECS
        : LINUX_VIDEO_CODECS
    if (!allowedCodecs.has(vCodec)) return false
  }

  return true
}

/** Starts Linux's video server (with video previews on) and returns its URL */
export async function getServerUrl(): Promise<string | null> {
  if (!getPlatform().isLinux || !isVideoPreviewAvailable) {
    return null
  }

  if (window.__serverUrl) {
    return window.__serverUrl
  }

  try {
    const serverUrl = await invoke<string>('start_video_server')
    window.__serverUrl = serverUrl
    return serverUrl
  } catch (error) {
    // biome-ignore lint/suspicious/noConsole: <>
    console.error('Failed to start the video server:', error)
    return null
  }
}

export function isTauriAssetUrl(url: string): boolean {
  return (
    url.startsWith('asset://') ||
    url.startsWith('http://asset.localhost/') ||
    url.startsWith('https://asset.localhost/')
  )
}

export async function constructVideoUrl(filePath: string): Promise<string> {
  if (getPlatform().isLinux) {
    const serverUrl = await getServerUrl()

    if (!serverUrl) {
      return filePath
    }

    try {
      const [assetPath, query] = filePath.split('?')
      const serverSrc = await invoke<string>('construct_video_url', {
        filePath: assetPath,
      })
      return query
        ? `${serverSrc}${serverSrc.includes('?') ? '&' : '?'}${query}`
        : serverSrc
    } catch (error) {
      // Links are only made by the backend, with the server's secret
      // biome-ignore lint/suspicious/noConsole: <>
      console.error('Failed to generate video URL:', error)
      return filePath
    }
  }

  return filePath
}

/** Container a video is written as, resolving "Same as input" and input-only aliases. */
export function getOutputVideoContainer(
  convertToExtension: string | undefined,
  sourceExtension: string | null | undefined,
) {
  const extension =
    convertToExtension === '-' ? sourceExtension : convertToExtension
  switch (extension) {
    case 'm4v':
      return 'mp4'
    case 'mts':
    case 'm2ts':
      return 'ts'
    default:
      return extension ?? ''
  }
}

type Dimensions = { width: number; height: number }

/**
 * Size of a video after its transforms: the crop size when cropped (the crop is applied after the
 * rotations & the tilt), otherwise the original size with width & height swapped by quarter-turn
 * rotations, grown to hold the tilt.
 */
export function getTransformedDimensions(
  dimensions: Dimensions,
  transformHistory: readonly MediaTransformHistory[] | null | undefined,
): Dimensions {
  let isQuarterTurned = false
  let straighten = 0
  let crop: Dimensions | null = null
  for (const action of transformHistory ?? []) {
    if (action.type === 'rotate' && Math.abs(action.value % 180) === 90) {
      isQuarterTurned = !isQuarterTurned
    } else if (action.type === 'straighten') {
      straighten = action.value
    } else if (action.type === 'crop') {
      crop = { width: action.value.width, height: action.value.height }
    }
  }
  if (crop) return crop
  const turned = isQuarterTurned
    ? { width: dimensions.height, height: dimensions.width }
    : dimensions
  if (!straighten) return turned
  const box = getRotatedSize(turned, straighten)
  return { width: Math.round(box.width), height: Math.round(box.height) }
}

/**
 * Dimensions with the longer side (the width of a landscape media, the height of a portrait one)
 * scaled to `longerSide`, keeping the aspect ratio, rounded to even numbers (required by video
 * encoders). Smaller media is upscaled; `null` without a size.
 */
export function getLongerSideDimensions(
  dimensions: Dimensions,
  longerSide: number | null,
): [number, number] | null {
  const { width, height } = dimensions
  if (!longerSide || !width || !height) return null

  const originalLongerSide = Math.max(width, height)

  const toEven = (value: number) => Math.max(2, Math.round(value / 2) * 2)
  const scale = longerSide / originalLongerSide
  return [toEven(width * scale), toEven(height * scale)]
}
