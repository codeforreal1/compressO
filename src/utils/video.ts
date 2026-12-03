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

/** Max file size (1 GB) for live `<video>` preview over Tauri's `asset://` scheme. */
const MAX_ASSET_VIDEO_PREVIEW_BYTES = 1024 * 1024 * 1024

const MACOS_WEBVIEW_MEDIA_EXTENSIONS = new Set([
  'mp4',
  'mov',
  'm4v',
  'mp3',
  'm4a',
  'wav',
  'aac',
  'aiff',
  'aif',
  'flac',
  'caf',
])

const WINDOWS_WEBVIEW_MEDIA_EXTENSIONS = new Set([
  'mp4',
  'webm',
  'mkv',
  'mov',
  'm4v',
  'mp3',
  'm4a',
  'wav',
  'ogg',
  'opus',
  'flac',
  'aac',
])

/**
 * Whether a specific video/audio file can be safely played inside the webview `<video>` element.
 *
 * macOS WKWebView (AVFoundation) cannot play Matroska (`.mkv`) or other non-Safari containers, and
 * probing multi-GB files over Tauri's `asset://` `WKURLSchemeHandler` can freeze/OOM the WebContent
 * process. Those files fall back to their FFmpeg-extracted static thumbnail while compression still
 * runs normally.
 */
export function canPreviewVideoInWebview(
  extension?: string | null,
  sizeInBytes?: number | null,
): boolean {
  if (!isVideoPreviewAvailable) return false

  const platform = getPlatform()
  if (
    !platform.isLinux &&
    typeof sizeInBytes === 'number' &&
    sizeInBytes > MAX_ASSET_VIDEO_PREVIEW_BYTES
  ) {
    return false
  }

  const ext = extension?.trim().replace(/^\./, '').toLowerCase()
  if (!ext) return true

  if (platform.isMacOS) {
    return MACOS_WEBVIEW_MEDIA_EXTENSIONS.has(ext)
  }
  if (platform.isWindows) {
    return WINDOWS_WEBVIEW_MEDIA_EXTENSIONS.has(ext)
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
