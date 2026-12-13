import { core } from '@tauri-apps/api'
import { TimelineAction, TimelineRow } from '@xzdarcy/timeline-engine'
import { motion } from 'framer-motion'
import isEqual from 'lodash/isEqual'
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import { Trans, useTranslation } from 'react-i18next'
import { PhotoView } from 'react-photo-view'
import type ReactPlayer from 'react-player'
import { OnProgressProps } from 'react-player/base'
import { toast } from 'sonner'
import { useSnapshot } from 'valtio'

import AudioWaveform from '@/components/AudioWaveform'
import Button from '@/components/Button'
import Icon from '@/components/Icon'
import Image from '@/components/Image'
import ImageViewer from '@/components/ImageViewer'
import Popover, { PopoverContent, PopoverTrigger } from '@/components/Popover'
import SettingLink from '@/components/SettingLink'
import Spinner from '@/components/Spinner'
import useTimelineEngine from '@/components/Timeline/useTimelineEngine'
import TimeScrubber from '@/components/TimeScrubber'
import Tooltip from '@/components/Tooltip'
import VideoPlayer, { VideoPlayerRef } from '@/components/VideoPlayer'
import WatermarkOverlay from '@/components/WatermarkOverlay'
import { useAudioWaveform } from '@/hooks/useAudioWaveform'
import { useImagePreview } from '@/hooks/useImagePreview'
import { usePlayPauseOnSpace } from '@/hooks/usePlayPauseOnSpace'
import { settingsStore } from '@/stores/settingsStore'
import { logError } from '@/tauri/commands/app'
import { generateVideoThumbnail } from '@/tauri/commands/ffmpeg'
import { copyFileToClipboard } from '@/tauri/commands/fs'
import { isAudioExtension } from '@/types/compression'
import VideoTrimmerTimeline, {
  rowIds,
  scales,
  VideoTrimmerTimelineRef,
} from '@/ui/VideoTrimmerTimeline'
import { isOutputPreviewPending } from '@/utils/outputPreview'

const PdfViewer = lazy(() => import('@/components/PdfViewer'))
const OfficeViewer = lazy(() => import('@/components/OfficeViewer'))

import { formatDuration } from '@/utils/string'
import { getTransformPreview, renderTransformPreview } from '@/utils/transform'
import {
  canPreviewVideoInWebview,
  constructVideoUrl,
  isVideoPreviewAvailable,
} from '@/utils/video'
import MediaTransformer from './MediaTransformer'
import { appProxy } from '../-state'

type MediaThumbnailProps = {
  mediaIndex: number
  /** Shows the media without its transforms (crop, rotation, flip), e.g. to compare */
  showOriginal?: boolean
  isMuted?: boolean
}

function MediaThumbnailContent({
  mediaIndex,
  showOriginal,
  isMuted = false,
}: MediaThumbnailProps) {
  const { t } = useTranslation()

  const {
    state: { media, isCompressing, isSaving },
  } = useSnapshot(appProxy)
  const mediaFile = media.length > 0 ? media[mediaIndex] : null
  const outputPreviewPending = isOutputPreviewPending(mediaFile, {
    isCompressing,
    isSaving,
  })
  const {
    path: mediaPath,
    pathRaw: mediaPathRaw,
    compressedFile,
    isProcessCompleted,
  } = mediaFile ?? {}
  const { thumbnailPath: videoThumbnailPath } = mediaFile ?? {}
  // Another output looked at while the saved one stays on disk (see `previewOutputOption`)
  const previewOption =
    mediaFile?.type === 'video' ? mediaFile.compressedFile?.previewOption : null
  const {
    shouldTransformVideo,
    isVideoTransformEditMode,
    shouldWatermarkVideo,
    watermarkVideoConfig,
    isVideoWatermarkEditMode,
    trimConfig,
    isVideoTrimEditMode,
    shouldTrimVideo,
  } = mediaFile?.type === 'video' ? (mediaFile?.config ?? {}) : {}

  const {
    shouldTransformImage,
    isImageTransformEditMode,
    shouldWatermarkImage,
    watermarkImageConfig,
    isImageWatermarkEditMode,
  } = mediaFile?.type === 'image' ? (mediaFile?.config ?? {}) : {}

  const { enableAudioWaveforms: isWaveformSettingOn } =
    useSnapshot(settingsStore)
  // Drawn over the player, which Linux only has with video previews on
  const enableAudioWaveforms = isWaveformSettingOn && isVideoPreviewAvailable
  const playerRef = useRef<VideoPlayerRef | null>(null)
  const trimmerRef = useRef<VideoTrimmerTimelineRef | null>(null)
  const trimConfigSetDebounceRef = useRef<NodeJS.Timeout | null>(null)
  const pendingTimelineDataRef = useRef<TimelineRow[] | null>(null)
  const resumeAfterSeekTimeoutRef = useRef<NodeJS.Timeout | null>(null)
  const resumeAfterSeekRef = useRef(false)
  const isSyncingTimelineFromPlayerRef = useRef(false)
  const ignorePlayerProgressRef = useRef(false)
  const isTimelineInteractionRef = useRef(false)
  const audioRef = useRef<HTMLAudioElement | null>(null)
  const lastPreviewSourceRef = useRef(mediaPathRaw)
  const notifiedUnplayableSourceRef = useRef<string | null>(null)
  const [isAudioPlaying, setIsAudioPlaying] = useState(false)
  const [waveformPlayer, setWaveformPlayer] = useState<HTMLMediaElement | null>(
    null,
  )
  const [playbackDuration, setPlaybackDuration] = useState(0)
  const attachAudioPlayer = useCallback((element: HTMLAudioElement | null) => {
    audioRef.current = element
    setWaveformPlayer(element)
  }, [])
  const thumbnailCacheRef = useRef<Record<string, string>>({})
  const [isCopyingFrame, setIsCopyingFrame] = useState(false)

  const handleCopyCurrentFrame = useCallback(async () => {
    const targetMedia = appProxy.state.media[mediaIndex]
    if (
      !targetMedia ||
      targetMedia.type !== 'video' ||
      !targetMedia.videoDuration ||
      !mediaPathRaw ||
      !playerRef.current
    ) {
      toast.error(t('thumbnail.copyFrameUnavailable'))
      return
    }

    setIsCopyingFrame(true)
    try {
      const currentTime = playerRef.current.playerRef?.getCurrentTime?.() ?? 0
      const videoDuration = targetMedia.videoDuration
      const targetDuration =
        currentTime >= videoDuration
          ? currentTime - 0.02
          : currentTime <= 0
            ? 0.02
            : currentTime
      const timestamp = formatDuration(targetDuration)

      const result = await generateVideoThumbnail(mediaPathRaw, timestamp)

      await copyFileToClipboard(result.filePath)
      toast.success(t('thumbnail.frameCopied'))
    } catch {
      toast.error(t('thumbnail.copyFrameFailed'))
    } finally {
      setIsCopyingFrame(false)
    }
  }, [mediaPathRaw, mediaIndex, t])

  const beginTimelineInteraction = useCallback(() => {
    if (isTimelineInteractionRef.current) return
    isTimelineInteractionRef.current = true
    ignorePlayerProgressRef.current = true
    if (resumeAfterSeekTimeoutRef.current) {
      clearTimeout(resumeAfterSeekTimeoutRef.current)
      resumeAfterSeekTimeoutRef.current = null
    }

    const player = playerRef.current
    if (player?.playerRef && player.getPlaybackState() === 'playing') {
      resumeAfterSeekRef.current = true
      player.pauseVideo()
      // Pauses the media now, before the render that applies `pauseVideo`
      player.getInternalPlayer()?.pause()
    }
  }, [])

  const endTimelineInteraction = useCallback(() => {
    if (!isTimelineInteractionRef.current) return
    isTimelineInteractionRef.current = false
    ignorePlayerProgressRef.current = false
    if (resumeAfterSeekRef.current) {
      resumeAfterSeekRef.current = false
      playerRef.current?.playVideo()
    }
  }, [])

  /**
   * Jumps the preview to a time chosen from the trim timeline, its time field or a trim handle.
   * Seeking while the video plays can be overridden by its progress, so playback is paused for the
   * seek and resumed afterwards if it was playing.
   */
  const seekTimelinePreview = useCallback((time: number) => {
    // The player's own progress is written to the timeline here; that must not seek it back
    if (isSyncingTimelineFromPlayerRef.current) return

    const player = playerRef.current
    if (!player?.playerRef) return

    ignorePlayerProgressRef.current = true
    if (!isTimelineInteractionRef.current) {
      if (player.getPlaybackState() === 'playing') {
        resumeAfterSeekRef.current = true
        player.pauseVideo()
        // Pauses the media now, before the render that applies `pauseVideo`
        player.getInternalPlayer()?.pause()
      }

      if (resumeAfterSeekTimeoutRef.current) {
        clearTimeout(resumeAfterSeekTimeoutRef.current)
      }
      resumeAfterSeekTimeoutRef.current = setTimeout(() => {
        resumeAfterSeekTimeoutRef.current = null
        ignorePlayerProgressRef.current = false
        if (resumeAfterSeekRef.current) {
          resumeAfterSeekRef.current = false
          playerRef.current?.playVideo()
        }
      }, 300)
    }

    player.playerRef.seekTo(time, 'seconds')
    // Keeps the player's own timeline on the jumped time while playback is paused
    player.setTimelineTime(time)
  }, [])

  const commitTimelineData = useCallback(
    (data: TimelineRow[]) => {
      const trimRow = data.find((d) => d.id === rowIds.videoTrim)
      const watermarkRow = data.find((d) => d.id === rowIds.watermarkTrim)
      const target = appProxy.state.media[mediaIndex]
      if (target?.type === 'video' && target.config) {
        if (trimRow) {
          target.config.trimConfig = trimRow.actions
        }
        if (
          target.config.shouldWatermarkVideo &&
          target.config.watermarkVideoConfig
        ) {
          target.config.watermarkVideoConfig.timeRanges = watermarkRow
            ? watermarkRow.actions
            : undefined
        }
      }
    },
    [mediaIndex],
  )

  const flushPendingTimelineData = useCallback(() => {
    if (trimConfigSetDebounceRef.current) {
      clearTimeout(trimConfigSetDebounceRef.current)
      trimConfigSetDebounceRef.current = null
    }
    if (pendingTimelineDataRef.current) {
      commitTimelineData(pendingTimelineDataRef.current)
      pendingTimelineDataRef.current = null
    }
  }, [commitTimelineData])

  // A queued resume or seek flag must not outlive the preview; flush any pending timeline edits too
  useEffect(
    () => () => {
      if (resumeAfterSeekTimeoutRef.current) {
        clearTimeout(resumeAfterSeekTimeoutRef.current)
      }
      resumeAfterSeekTimeoutRef.current = null
      resumeAfterSeekRef.current = false
      ignorePlayerProgressRef.current = false
      isTimelineInteractionRef.current = false
      flushPendingTimelineData()
    },
    [flushPendingTimelineData],
  )

  const {
    setTime: setTimelineTime,
    autoScrollCursorToCurrentTime,
    refreshTimeline,
  } = useTimelineEngine({
    timelineState: trimmerRef,
    totalDuration:
      mediaFile?.type === 'video' ? (mediaFile.videoDuration ?? 0) : 0,
    onPlay: () => {
      playerRef.current?.playVideo?.()
    },
    onPause: () => {
      playerRef.current?.pauseVideo?.()
    },
    onEnd: () => {
      playerRef.current?.pauseVideo?.()
    },
    onSeek: seekTimelinePreview,
  })

  // Crop on the frame at the current playback time when the transform editor opens. Driven by the
  // snapshot value (not `subscribeKey` on the config object), since the config/media objects get
  // replaced (batch config normalization, resets, snapshot restores) which left a subscription stale.
  useEffect(() => {
    if (!isVideoTransformEditMode) return

    const generateThumbnailAtCurrentTime = async () => {
      const targetMedia = appProxy.state.media[mediaIndex]
      if (
        targetMedia?.type !== 'video' ||
        !targetMedia.pathRaw ||
        !(playerRef.current || trimmerRef.current)
      )
        return

      playerRef.current?.pauseVideo()
      const currentTime = playerRef.current
        ? playerRef.current.playerRef?.getCurrentTime?.()
        : trimmerRef.current?.getTime?.()
      if (currentTime == null || Number.isNaN(currentTime)) return

      try {
        const targetDuration =
          currentTime >= targetMedia.videoDuration!
            ? currentTime - 0.02
            : currentTime <= 0
              ? 0.02
              : currentTime
        const timestamp = formatDuration(targetDuration)

        let thumbnailPath = thumbnailCacheRef.current[timestamp]

        if (!thumbnailPath) {
          const result = await generateVideoThumbnail(
            targetMedia.pathRaw,
            timestamp,
          )

          thumbnailPath = result.filePath
          thumbnailCacheRef.current[timestamp] = thumbnailPath
        }

        // Re-read in case the media entry was replaced while generating
        const latestMedia = appProxy.state.media[mediaIndex]
        if (
          latestMedia?.type === 'video' &&
          latestMedia.pathRaw === targetMedia.pathRaw
        ) {
          latestMedia.thumbnailPathRaw = thumbnailPath
          latestMedia.thumbnailPath = core.convertFileSrc(thumbnailPath)
        }
      } catch {}
    }

    generateThumbnailAtCurrentTime()
  }, [isVideoTransformEditMode, mediaIndex])

  // biome-ignore lint/correctness/useExhaustiveDependencies: <Clear thumbnail cache when video changes>
  useEffect(() => {
    thumbnailCacheRef.current = {}
  }, [mediaIndex])

  // When the user clicks "New random path", restart playback from 0s so they can watch the new
  // dynamic trajectory across the configured interval.
  const watermarkPreviewSeq =
    mediaFile?.type === 'video' ? mediaFile.watermarkPreviewSeq : undefined
  const previousWatermarkPreviewSeqRef = useRef(watermarkPreviewSeq)
  useEffect(() => {
    if (
      watermarkPreviewSeq == null ||
      watermarkPreviewSeq === previousWatermarkPreviewSeqRef.current
    ) {
      previousWatermarkPreviewSeqRef.current = watermarkPreviewSeq
      return
    }
    previousWatermarkPreviewSeqRef.current = watermarkPreviewSeq
    const player = playerRef.current
    if (!player) return
    player.playerRef?.seekTo(0, 'seconds')
    player.setTimelineTime(0)
    player.playVideo()
  }, [watermarkPreviewSeq])

  // When the trim editor opens/closes, pause (on open) and move the timeline playhead to the
  // player's current time. Driven by the snapshot value rather than `subscribeKey` on the config
  // object, which went stale whenever the config/media objects were replaced.
  const previousTrimEditModeRef = useRef(isVideoTrimEditMode)
  useEffect(() => {
    if (previousTrimEditModeRef.current === isVideoTrimEditMode) return
    previousTrimEditModeRef.current = isVideoTrimEditMode

    if (!isVideoTrimEditMode) {
      flushPendingTimelineData()
    }

    if (!playerRef.current) return
    if (isVideoTrimEditMode) {
      playerRef.current.pauseVideo()
    }

    const timeoutId = setTimeout(() => {
      const currentTime = playerRef.current?.playerRef?.getCurrentTime?.()
      if (currentTime != null && !Number.isNaN(currentTime)) {
        setTimelineTime(currentTime)
        autoScrollCursorToCurrentTime(scales, {
          onlyOnOutOfView: false,
        })
      }
    }, 100)
    return () => clearTimeout(timeoutId)
  }, [
    isVideoTrimEditMode,
    autoScrollCursorToCurrentTime,
    setTimelineTime,
    flushPendingTimelineData,
  ])

  const showTrimmerLayout =
    shouldTrimVideo && isVideoTrimEditMode && !isProcessCompleted

  // Transforms set by a preset have no preview yet (the editor renders one when used), so it is
  // rendered here, for the media being shown
  const transformConfigToPreview =
    mediaFile?.type === 'image'
      ? shouldTransformImage && mediaFile.extension !== 'gif'
        ? mediaFile.config.transformImageConfig
        : undefined
      : mediaFile?.type === 'video' && shouldTransformVideo
        ? mediaFile.config.transformVideoConfig
        : undefined
  const isEditingTransform = !!(
    isImageTransformEditMode || isVideoTransformEditMode
  )
  useEffect(() => {
    const transforms = transformConfigToPreview?.transforms
    const thumbnailPathRaw = appProxy.state.media[mediaIndex]?.thumbnailPathRaw
    if (
      !transforms ||
      transformConfigToPreview?.previewUrl ||
      isEditingTransform ||
      isProcessCompleted ||
      !thumbnailPathRaw
    ) {
      return
    }
    let isCancelled = false
    renderTransformPreview(core.convertFileSrc(thumbnailPathRaw), transforms)
      .then((previewUrl) => {
        const targetMedia = appProxy.state.media[mediaIndex]
        const targetConfig =
          targetMedia?.type === 'image'
            ? targetMedia.config.transformImageConfig
            : targetMedia?.type === 'video'
              ? targetMedia.config.transformVideoConfig
              : undefined
        // Only for the transforms it was rendered for
        if (
          isCancelled ||
          !targetConfig ||
          targetConfig.previewUrl ||
          !isEqual(targetConfig.transforms, transforms)
        ) {
          URL.revokeObjectURL(previewUrl)
          return
        }
        targetConfig.previewUrl = previewUrl
      })
      .catch(() => {})
    return () => {
      isCancelled = true
    }
  }, [
    transformConfigToPreview,
    isEditingTransform,
    isProcessCompleted,
    mediaIndex,
  ])

  const showTransformerLayout =
    ((shouldTransformVideo && isVideoTransformEditMode) ||
      (shouldTransformImage && isImageTransformEditMode)) &&
    !isProcessCompleted
  const showMainTimelinePlayer =
    isVideoPreviewAvailable &&
    !(showTrimmerLayout || showTransformerLayout || isProcessCompleted)

  // Rendered result of the crop/rotate/flip, so the preview reflects the applied transforms
  const transformedThumbnailPreview = showOriginal
    ? undefined
    : mediaFile?.type === 'image' && shouldTransformImage
      ? mediaFile.config.transformImageConfig?.previewUrl
      : mediaFile?.type === 'video' && shouldTransformVideo
        ? mediaFile.config.transformVideoConfig?.previewUrl
        : undefined

  // Animated gifs preview the transforms live with css (like videos) instead of the still snapshot
  const gifTransformPreview = useMemo(
    () =>
      !showOriginal &&
      mediaFile?.type === 'image' &&
      mediaFile.extension === 'gif' &&
      shouldTransformImage &&
      !isProcessCompleted &&
      mediaFile.config.transformImageConfig?.transformHistory &&
      mediaFile.dimensions
        ? getTransformPreview(
            mediaFile.config.transformImageConfig.transformHistory,
            mediaFile.dimensions.width,
            mediaFile.dimensions.height,
          )
        : null,
    [mediaFile, shouldTransformImage, isProcessCompleted, showOriginal],
  )

  const thumbnailPath =
    (gifTransformPreview ? undefined : transformedThumbnailPreview) ??
    mediaFile?.thumbnailPath ??
    mediaPath

  // The compressed output already has the transforms applied
  const videoTransformHistory =
    mediaFile?.type === 'video' &&
    shouldTransformVideo &&
    !isProcessCompleted &&
    !showOriginal
      ? mediaFile.config.transformVideoConfig?.transformHistory
      : null

  // Kept segments, so the player timeline can mark the trimmed out parts
  const trimSegments = useMemo(
    () =>
      shouldTrimVideo ? trimConfig?.filter((a) => a.end >= a.start) : null,
    [shouldTrimVideo, trimConfig],
  )

  // Re-compressing writes to the same output file, so give each result a unique url to
  // bypass the webview's image cache (otherwise a previous result can be shown)
  const outputImagePreview = useImagePreview(
    mediaFile?.type === 'image' && !outputPreviewPending
      ? (compressedFile?.savedPath ?? compressedFile?.pathRaw)
      : undefined,
    compressedFile,
    thumbnailPath,
  )
  const compressedFileSrc = useMemo(
    () =>
      outputImagePreview ??
      (compressedFile?.path ? `${compressedFile.path}?v=${Date.now()}` : ''),
    [compressedFile, outputImagePreview],
  )

  // Saving moves the output out of the cache, so saved outputs are loaded from where they were saved
  const savedOutputSrc = previewOption
    ? core.convertFileSrc(previewOption.pathRaw)
    : compressedFile?.isSaved && compressedFile.savedPath
      ? (outputImagePreview ?? core.convertFileSrc(compressedFile.savedPath))
      : null

  // The source and compressed output can have different playback support. Retry video once for
  // each new file, after any automatic save has finished moving it out of the cache.
  const playbackSourcePath = isProcessCompleted
    ? (previewOption?.pathRaw ??
      compressedFile?.savedPath ??
      compressedFile?.pathRaw)
    : mediaPathRaw
  const activeVideoExtension =
    isProcessCompleted && compressedFile?.isSuccessful
      ? (compressedFile.extension ?? mediaFile?.extension)
      : mediaFile?.extension
  const activeVideoCodec =
    mediaFile?.type === 'video' && !isProcessCompleted
      ? mediaFile.videoInfoRaw?.videoStreams?.find(
          (s) => s.codec !== 'mjpeg' && s.codec !== 'png',
        )?.codec
      : undefined
  const activeAudioCodec =
    mediaFile?.type === 'video' && mediaFile.isAudioFile && !isProcessCompleted
      ? mediaFile.videoInfoRaw?.audioStreams?.[0]?.codec
      : undefined
  const canPreviewCurrentVideo =
    mediaFile?.type === 'video' &&
    canPreviewVideoInWebview({
      extension: activeVideoExtension,
      videoCodec: activeVideoCodec,
      audioCodec: activeAudioCodec,
      isAudioFile: mediaFile.isAudioFile,
    })

  const isPlaybackSourceStable = !outputPreviewPending
  const isAudioMedia =
    mediaFile?.type === 'video' && Boolean(mediaFile.isAudioFile)
  useEffect(() => {
    if (
      mediaFile?.type !== 'video' ||
      !isVideoPreviewAvailable ||
      canPreviewCurrentVideo ||
      !isPlaybackSourceStable ||
      !playbackSourcePath ||
      notifiedUnplayableSourceRef.current === playbackSourcePath
    ) {
      return
    }
    notifiedUnplayableSourceRef.current = playbackSourcePath
    toast.warning(
      isAudioMedia
        ? t('thumbnail.audioUnplayable')
        : t('thumbnail.switchingToImage'),
    )
  }, [
    mediaFile?.type,
    isAudioMedia,
    canPreviewCurrentVideo,
    isPlaybackSourceStable,
    playbackSourcePath,
    t,
  ])

  useEffect(() => {
    if (
      mediaFile?.type !== 'video' ||
      !isPlaybackSourceStable ||
      !playbackSourcePath ||
      lastPreviewSourceRef.current === playbackSourcePath
    ) {
      return
    }
    lastPreviewSourceRef.current = playbackSourcePath
    const current = appProxy.state.media[mediaIndex]
    if (current?.type === 'video' && current.pathRaw === mediaPathRaw) {
      current.previewMode = canPreviewCurrentVideo ? 'video' : 'image'
    }
  }, [
    mediaFile?.type,
    mediaIndex,
    mediaPathRaw,
    isPlaybackSourceStable,
    playbackSourcePath,
    canPreviewCurrentVideo,
  ])

  // Audio extracted from a video: show the video's thumbnail with an audio player
  const isAudioOutput =
    !!isProcessCompleted &&
    !outputPreviewPending &&
    isAudioExtension(compressedFile?.extension)
  const audioOutputSrc = isAudioOutput
    ? (savedOutputSrc ?? compressedFileSrc)
    : undefined
  // Linux's webview cannot play media from asset links, so it is played through the app's local
  // server, as videos are (see `constructVideoUrl`); elsewhere the asset link is played as it is
  const [audioPlaybackSrc, setAudioPlaybackSrc] = useState<string>()
  useEffect(() => {
    if (!audioOutputSrc) {
      setAudioPlaybackSrc(undefined)
      return
    }
    let isCurrent = true
    ;(async () => {
      // Without the cache-busting `?v=`, which would be read as part of the file's path
      const [assetSrc] = audioOutputSrc.split('?')
      const serverSrc = await constructVideoUrl(assetSrc).catch(() => assetSrc)
      if (!isCurrent) return
      setAudioPlaybackSrc(
        serverSrc === assetSrc
          ? audioOutputSrc
          : `${serverSrc}${serverSrc.includes('?') ? '&' : '?'}v=${Date.now()}`,
      )
    })()
    return () => {
      isCurrent = false
    }
  }, [audioOutputSrc])

  const toggleAudioPlayback = useCallback(() => {
    const audio = audioRef.current
    if (!audio) return
    if (audio.paused) {
      audio.play().catch(() => {})
    } else {
      audio.pause()
    }
  }, [])
  usePlayPauseOnSpace(!!audioOutputSrc, toggleAudioPlayback)

  // biome-ignore lint/correctness/useExhaustiveDependencies: A new source must not inherit the previous output's duration.
  useEffect(() => {
    setPlaybackDuration(0)
  }, [playbackSourcePath])
  const waveformData = useAudioWaveform({
    path: mediaFile?.type === 'video' ? playbackSourcePath : null,
    duration: isProcessCompleted
      ? playbackDuration
      : mediaFile?.type === 'video'
        ? (mediaFile.videoDuration ?? playbackDuration)
        : 0,
    sizeInBytes: isProcessCompleted
      ? (previewOption?.sizeInBytes ?? compressedFile?.sizeInBytes)
      : mediaFile?.sizeInBytes,
    enabled:
      enableAudioWaveforms &&
      canPreviewCurrentVideo &&
      !isCompressing &&
      !isSaving &&
      isPlaybackSourceStable &&
      !(
        mediaFile?.type === 'video' &&
        mediaFile.videoInfoRaw?.audioStreams?.length === 0
      ),
  })

  const waveform = enableAudioWaveforms ? waveformData : null

  // An audio file plays like a video, over its cover art (or a music icon), as it has no picture
  const isAudioFile = mediaFile?.type === 'video' && !!mediaFile.isAudioFile
  const isSvgImageOutput =
    mediaFile?.type === 'image' &&
    (mediaFile.config.convertToExtension === 'svg' ||
      (mediaFile.extension === 'svg' &&
        mediaFile.config.convertToExtension === '-'))
  const isVideoWatermarkEditActive = Boolean(
    mediaFile?.type === 'video' &&
      !isAudioFile &&
      !isProcessCompleted &&
      shouldWatermarkVideo &&
      isVideoWatermarkEditMode &&
      watermarkVideoConfig?.imagePath,
  )
  const isImageWatermarkEditActive = Boolean(
    mediaFile?.type === 'image' &&
      !isSvgImageOutput &&
      !isProcessCompleted &&
      shouldWatermarkImage &&
      isImageWatermarkEditMode &&
      watermarkImageConfig?.imagePath,
  )
  const showVideoWatermarkOverlay = Boolean(
    mediaFile?.type === 'video' &&
      !isAudioFile &&
      !isProcessCompleted &&
      !showOriginal &&
      !isAudioOutput &&
      !isAudioExtension(mediaFile.config.convertToExtension) &&
      shouldWatermarkVideo &&
      watermarkVideoConfig?.imagePath,
  )
  const showImageWatermarkOverlay = Boolean(
    mediaFile?.type === 'image' &&
      !isSvgImageOutput &&
      !isProcessCompleted &&
      !showOriginal &&
      shouldWatermarkImage &&
      watermarkImageConfig?.imagePath,
  )
  const activeWatermarkSource = showVideoWatermarkOverlay
    ? watermarkVideoConfig
    : showImageWatermarkOverlay
      ? watermarkImageConfig
      : null
  const activeWatermarkConfig = activeWatermarkSource
    ? {
        imagePath: activeWatermarkSource.imagePath,
        x: activeWatermarkSource.x,
        y: activeWatermarkSource.y,
        width: activeWatermarkSource.width,
        opacity: activeWatermarkSource.opacity,
        saturation: activeWatermarkSource.saturation,
        isDynamic: showVideoWatermarkOverlay
          ? Boolean(activeWatermarkSource.isDynamic)
          : false,
        dynamicMode: activeWatermarkSource.dynamicMode,
        dynamicInterval: activeWatermarkSource.dynamicInterval,
        dynamicSpeed: activeWatermarkSource.dynamicSpeed,
        dynamicSeed: activeWatermarkSource.dynamicSeed,
        dynamicStartFromCenter: activeWatermarkSource.dynamicStartFromCenter,
        dynamicBounds:
          showVideoWatermarkOverlay && activeWatermarkSource.dynamicBounds
            ? {
                x: activeWatermarkSource.dynamicBounds.x,
                y: activeWatermarkSource.dynamicBounds.y,
                width: activeWatermarkSource.dynamicBounds.width,
                height: activeWatermarkSource.dynamicBounds.height,
              }
            : null,
        timeRanges:
          showVideoWatermarkOverlay && shouldTrimVideo
            ? activeWatermarkSource.timeRanges?.map((range) => ({
                start: range.start,
                end: range.end,
              }))
            : undefined,
      }
    : null
  const watermarkOverlay = activeWatermarkConfig ? (
    <WatermarkOverlay
      config={activeWatermarkConfig}
      isEditMode={isVideoWatermarkEditActive || isImageWatermarkEditActive}
      mediaElement={
        showVideoWatermarkOverlay
          ? (waveformPlayer ??
            (playerRef.current?.getInternalPlayer() as HTMLMediaElement | null))
          : null
      }
      onChange={(updates) => {
        const target = appProxy.state.media[mediaIndex]
        if (target?.type === 'video' && target.config?.watermarkVideoConfig) {
          target.config.watermarkVideoConfig.x = updates.x
          target.config.watermarkVideoConfig.y = updates.y
          target.config.watermarkVideoConfig.width = updates.width
          if (updates.dynamicBounds !== undefined) {
            target.config.watermarkVideoConfig.dynamicBounds =
              updates.dynamicBounds
          }
          target.isConfigDirty = true
        } else if (
          target?.type === 'image' &&
          target.config?.watermarkImageConfig
        ) {
          target.config.watermarkImageConfig.x = updates.x
          target.config.watermarkImageConfig.y = updates.y
          target.config.watermarkImageConfig.width = updates.width
          target.isConfigDirty = true
        }
      }}
    />
  ) : null
  // The source dimensions can be unknown for unusual files; 16:9 keeps the preview in a sane box
  const videoWidth =
    mediaFile?.type === 'video' ? mediaFile.dimensions?.width : undefined
  const videoHeight =
    mediaFile?.type === 'video' ? mediaFile.dimensions?.height : undefined
  const transformedAspectRatio = useMemo(() => {
    if (
      isAudioFile ||
      !videoWidth ||
      !videoHeight ||
      !videoTransformHistory?.length
    ) {
      return null
    }
    return (
      getTransformPreview(videoTransformHistory, videoWidth, videoHeight)
        ?.aspectRatio ?? null
    )
  }, [isAudioFile, videoWidth, videoHeight, videoTransformHistory])
  const videoAspectRatio =
    transformedAspectRatio ??
    (!isAudioFile && videoWidth && videoHeight
      ? videoWidth / videoHeight
      : 16 / 9)
  const audioFileBackdrop = isAudioFile ? (
    <div className="absolute inset-0 flex items-center justify-center overflow-hidden rounded-3xl border-1 border-zinc-200 dark:border-zinc-900">
      {waveform ? (
        <AudioWaveform waveform={waveform} mediaElement={waveformPlayer} />
      ) : videoThumbnailPath ? (
        <Image
          alt={t('thumbnail.coverArt')}
          src={videoThumbnailPath}
          className="h-full w-full object-contain"
          removeWrapper
        />
      ) : (
        <Icon name="music" size={160} className="text-primary" />
      )}
    </div>
  ) : null

  const documentPdfSrc =
    mediaFile?.type === 'document'
      ? isProcessCompleted && !outputPreviewPending
        ? (savedOutputSrc ?? compressedFileSrc ?? mediaFile.path)
        : mediaFile.path
      : null

  const imageToRenderSrc =
    isProcessCompleted && !outputPreviewPending
      ? (mediaFile?.type === 'video' &&
          mediaFile?.previewMode === 'image' &&
          mediaFile?.compressedFile?.extension !== 'gif') ||
        mediaFile?.type === 'document'
        ? mediaFile?.thumbnailPath!
        : (savedOutputSrc ?? compressedFileSrc)
      : thumbnailPath!

  return (
    <>
      <div className="relative w-full">
        <div className="relative w-full px-4">
          {mediaFile?.type === 'video' &&
          canPreviewCurrentVideo &&
          mediaFile.previewMode === 'video' &&
          mediaPath &&
          isPlaybackSourceStable &&
          !isAudioOutput &&
          (mediaFile?.isProcessCompleted
            ? mediaFile?.compressedFile?.extension !== 'gif'
            : true) ? (
            <motion.div
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              transition={{ delay: 0.5 }}
              className="relative"
            >
              {audioFileBackdrop}
              <VideoPlayer
                ref={playerRef}
                muted={isMuted}
                waveform={waveform}
                onReady={(player: ReactPlayer) =>
                  setWaveformPlayer(
                    player.getInternalPlayer() as HTMLMediaElement,
                  )
                }
                url={
                  isProcessCompleted && compressedFile
                    ? (savedOutputSrc ?? compressedFile.path!)
                    : mediaPath!
                }
                enableTimelinePlayer={showMainTimelinePlayer}
                progressInterval={10}
                controls={false}
                transformHistory={videoTransformHistory}
                trimSegments={trimSegments}
                playPauseOnSpaceKeydown={!showTransformerLayout}
                disablePlayPauseControlAtCenter={false}
                disablePlayPauseViaContainerClick={isVideoWatermarkEditActive}
                videoOverlay={watermarkOverlay}
                autoFocus
                containerClassName="w-full h-full"
                mediaContainerClassName="mx-auto overflow-hidden"
                mediaContainerStyle={{
                  width: `min(100%, calc(60vh * ${videoAspectRatio}))`,
                  height: '60vh',
                }}
                contextMenu={
                  !isProcessCompleted && !isAudioFile ? (
                    <div className="min-w-[120px] p-0">
                      <button
                        className="flex items-center gap-1 w-full px-2 py-2 text-xs text-left hover:bg-default-100 rounded-lg transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
                        onClick={handleCopyCurrentFrame}
                        disabled={isCopyingFrame}
                      >
                        <Icon name="copy" size={20} />
                        <span>{t('thumbnail.copyFrame')}</span>
                      </button>
                    </div>
                  ) : null
                }
                style={{
                  maxHeight: '60vh',
                }}
                config={{
                  file: {
                    attributes: {
                      crossOrigin: 'anonymous',
                      // ReactPlayer replaces the video's default style with these attributes, so
                      // the size must be repeated alongside the fit.
                      style: {
                        width: '100%',
                        height: '100%',
                        objectFit: 'contain',
                      },
                    },
                    tracks: [],
                    // Played as audio, whatever the format (e.g. FLAC, Opus)
                    forceAudio: isAudioFile,
                  },
                }}
                // Like the audio player after a compression; also at the bottom while editing
                // watermark so the center play button never covers the watermark
                isPlayPauseControlAtBottom={
                  isAudioFile || isVideoWatermarkEditActive
                }
                disableClosedCaptions
                onError={(error: any) => {
                  if (error.name !== 'AbortError') {
                    const current = appProxy.state.media[mediaIndex]
                    if (
                      appProxy.state.isCompressing ||
                      appProxy.state.isSaving ||
                      current?.compressedFile?.isSaving
                    ) {
                      return
                    }
                    const playerError = error?.target?.error ?? error
                    logError(
                      'Video preview playback failed',
                      `source=${playbackSourcePath}, code=${playerError?.code ?? 'unknown'}, message=${playerError?.message ?? String(error)}`,
                    )
                    toast.warning(
                      isAudioFile
                        ? t('thumbnail.audioUnplayable')
                        : t('thumbnail.switchingToImage'),
                    )
                    if (current?.type === 'video') {
                      current.previewMode = 'image'
                    }
                  }
                }}
                onProgress={({ playedSeconds }: OnProgressProps) => {
                  if (
                    !playerRef.current?.playerRef ||
                    ignorePlayerProgressRef.current
                  ) {
                    return
                  }
                  // The timeline follows the player here; this is not a seek request
                  isSyncingTimelineFromPlayerRef.current = true
                  setTimelineTime(playedSeconds)
                  isSyncingTimelineFromPlayerRef.current = false
                  autoScrollCursorToCurrentTime(scales)
                }}
                // ffmpeg duration is sometimes incorrect, so force set this duration to particular video
                onDuration={(duration: number) => {
                  setPlaybackDuration(duration)
                  if (
                    duration &&
                    !Number.isNaN(duration) &&
                    !appProxy.state.isProcessCompleted
                  ) {
                    if (appProxy.state.media[mediaIndex].type === 'video') {
                      appProxy.state.media[mediaIndex].videoDuration = duration
                    }
                    refreshTimeline()
                  }
                }}
                onPlay={() => {
                  setTimeout(() => {
                    autoScrollCursorToCurrentTime(scales)
                  }, 100)
                }}
                onArrowKeySeek={() => {
                  autoScrollCursorToCurrentTime(scales, {
                    onlyOnOutOfView: false,
                    smoothScrolling: true,
                  })
                }}
                timelineOverlay={
                  showMainTimelinePlayer ? (
                    <TimeScrubber
                      key={mediaFile.id ?? mediaPathRaw}
                      duration={mediaFile.videoDuration || playbackDuration}
                      onSeek={seekTimelinePreview}
                      onScrubStart={beginTimelineInteraction}
                      onScrubEnd={endTimelineInteraction}
                      isOverlay
                    />
                  ) : null
                }
              />
            </motion.div>
          ) : audioOutputSrc ? (
            // Audio extracted from a video has no picture: a music icon with the play button
            <div className="relative flex flex-col justify-center items-center gap-6 mx-auto w-full max-w-[740px] min-h-[420px] rounded-3xl border-1 border-zinc-200 dark:border-zinc-900">
              <div className="absolute inset-0">
                {waveform ? (
                  <AudioWaveform
                    waveform={waveform}
                    mediaElement={waveformPlayer}
                  />
                ) : (
                  <div className="h-full flex items-center justify-center">
                    <Icon name="music" size={160} className="text-primary" />
                  </div>
                )}
              </div>
              {/* Played like videos, so not where they cannot be played (Linux, with video
              previews off) */}
              {isVideoPreviewAvailable ? (
                <>
                  <audio
                    ref={attachAudioPlayer}
                    muted={isMuted}
                    onLoadedMetadata={(event) =>
                      setPlaybackDuration(event.currentTarget.duration)
                    }
                    key={audioPlaybackSrc}
                    src={audioPlaybackSrc}
                    onPlay={() => setIsAudioPlaying(true)}
                    onPause={() => setIsAudioPlaying(false)}
                    onEnded={() => setIsAudioPlaying(false)}
                    className="hidden"
                  />
                  <Button
                    onPress={toggleAudioPlayback}
                    variant="bordered"
                    isIconOnly
                    radius="full"
                    aria-label={
                      isAudioPlaying
                        ? t('thumbnail.pauseAudio')
                        : t('thumbnail.playAudio')
                    }
                    className="absolute bottom-4 left-1/2 -translate-x-1/2"
                  >
                    <Icon
                      name={isAudioPlaying ? 'pause' : 'play'}
                      size={20}
                      // On the frosted button: dark in light mode, as the player's (see `VideoPlayer`)
                      className="text-zinc-800 dark:text-white dark:drop-shadow-lg"
                    />
                  </Button>
                </>
              ) : null}
            </div>
          ) : isAudioFile ? (
            // An audio file that is not played here (Linux, with video previews off)
            <div className="relative mx-auto w-full max-w-[740px] aspect-video">
              {audioFileBackdrop}
            </div>
          ) : (
            <div
              className={
                mediaFile?.type === 'document'
                  ? 'relative w-full mx-auto'
                  : 'relative w-fit mx-auto'
              }
            >
              {gifTransformPreview ? (
                <div
                  className="relative overflow-hidden rounded-3xl border-1 border-zinc-200 dark:border-zinc-900"
                  style={{
                    aspectRatio: gifTransformPreview.aspectRatio,
                    // fit within 60vh without upscaling past the cropped size
                    width: `min(calc(60vh * ${gifTransformPreview.aspectRatio}), ${gifTransformPreview.croppedWidth}px)`,
                    maxWidth: '100%',
                  }}
                >
                  <div style={gifTransformPreview.frameStyle}>
                    <img
                      alt={t('preview.mediaToCompress')}
                      src={imageToRenderSrc}
                      style={gifTransformPreview.mediaStyle}
                    />
                  </div>
                </div>
              ) : mediaFile?.type === 'document' &&
                mediaFile.compressedFile?.isSuccessful &&
                mediaFile.compressedFile.pageOutputs?.length &&
                !mediaFile.compressedFile.pageOutputs[0].fileName
                  .toLowerCase()
                  .endsWith('.pdf') ? (
                <div className="flex justify-center">
                  <Image
                    alt={mediaFile.compressedFile.pageOutputs[0].fileName}
                    src={mediaFile.compressedFile.pageOutputs[0].path}
                    className="object-contain rounded-3xl max-h-[60vh] border-1 border-zinc-200 dark:border-zinc-900 min-w-[100px] min-h-[100px]"
                  />
                </div>
              ) : mediaFile?.type === 'document' &&
                documentPdfSrc &&
                mediaFile.extension?.toLowerCase() === 'pdf' ? (
                <Suspense
                  fallback={
                    <div className="flex items-center justify-center w-[260px] h-[340px] rounded-3xl border-1 border-zinc-200 dark:border-zinc-900 bg-zinc-100 dark:bg-zinc-900">
                      <Spinner />
                    </div>
                  }
                >
                  <PdfViewer
                    src={documentPdfSrc}
                    fallbackThumbnailSrc={imageToRenderSrc}
                    initialPageCount={mediaFile.documentInfoRaw?.pageCount}
                    jumpToPageRequest={mediaFile.jumpToPageRequest}
                    pageRotations={
                      !mediaFile.compressedFile?.isSuccessful &&
                      mediaFile.config.shouldSelectPages
                        ? mediaFile.config.pageRotations
                        : undefined
                    }
                    onPageChange={(page) => {
                      const live = appProxy.state.media[mediaIndex]
                      if (live?.type === 'document') {
                        live.currentPreviewPage = page
                      }
                    }}
                  />
                </Suspense>
              ) : mediaFile?.type === 'document' &&
                documentPdfSrc &&
                mediaFile.extension?.toLowerCase() !== 'pdf' ? (
                <Suspense
                  fallback={
                    <div className="flex items-center justify-center w-[260px] h-[340px] mx-auto rounded-3xl border-1 border-zinc-200 dark:border-zinc-900 bg-zinc-100 dark:bg-zinc-900">
                      <Spinner />
                    </div>
                  }
                >
                  <OfficeViewer
                    src={documentPdfSrc}
                    fileName={mediaFile.fileName ?? 'document.docx'}
                    extension={mediaFile.extension}
                  />
                </Suspense>
              ) : mediaFile?.type === 'document' && !imageToRenderSrc ? (
                <div className="flex flex-col items-center justify-center gap-3 w-[260px] h-[340px] mx-auto rounded-3xl border-1 border-zinc-200 dark:border-zinc-800 bg-zinc-100/80 dark:bg-zinc-900/70">
                  <Icon name="document" size={104} className="text-primary" />
                  {mediaFile.extension ? (
                    <span className="px-3 py-1 rounded-full text-xs font-semibold tracking-wide bg-primary/15 text-primary">
                      {mediaFile.extension.toUpperCase()}
                    </span>
                  ) : null}
                </div>
              ) : mediaFile?.type === 'document' && imageToRenderSrc ? (
                <div className="flex justify-center">
                  <Image
                    alt={t('preview.mediaToCompress')}
                    src={imageToRenderSrc}
                    className="object-contain rounded-3xl max-h-[60vh] border-1 border-zinc-200 dark:border-zinc-900 min-w-[100px] min-h-[100px]"
                  />
                </div>
              ) : (
                <Image
                  alt={t('preview.mediaToCompress')}
                  src={imageToRenderSrc}
                  className="object-contain rounded-3xl max-h-[60vh] border-1 border-zinc-200 dark:border-zinc-900 min-w-[100px] min-h-[100px]"
                />
              )}
              {(mediaFile?.type === 'video' || mediaFile?.type === 'image') &&
                watermarkOverlay}
              {!showTransformerLayout && mediaFile?.type !== 'document' ? (
                <div className="absolute bottom-3 right-3 z-[20] flex items-center gap-3 bg-zinc-900/10 dark:bg-zinc-900/40 min-h-[25px] px-2 rounded-2xl">
                  {mediaFile?.type === 'video' &&
                  mediaFile?.previewMode === 'image' ? (
                    <Popover>
                      <PopoverTrigger>
                        <button>
                          <Icon
                            name="info"
                            size={20}
                            className="cursor-pointer"
                          />
                        </button>
                      </PopoverTrigger>
                      <PopoverContent>
                        <div className="py-2 px-1 max-w-[250px]">
                          {isVideoPreviewAvailable ? (
                            <p>{t('thumbnail.videoUnplayable')}</p>
                          ) : (
                            <p>
                              <Trans
                                i18nKey="thumbnail.previewsOff"
                                components={{
                                  setting: (
                                    <SettingLink
                                      target={{ settingId: 'videoPreviews' }}
                                    />
                                  ),
                                }}
                              />
                            </p>
                          )}
                          {!isProcessCompleted ? (
                            <>
                              <br />
                              <p>{t('thumbnail.stillCompressible')}</p>
                            </>
                          ) : null}
                        </div>
                      </PopoverContent>
                    </Popover>
                  ) : null}

                  <ImageViewer
                    // @ts-ignore
                    providerProps={
                      mediaFile?.extension === 'svg' ||
                      (isProcessCompleted &&
                        mediaFile?.config?.convertToExtension === 'svg')
                        ? { photoWrapClassName: 'bg-zinc-800' }
                        : {}
                    }
                  >
                    <PhotoView
                      src={
                        (gifTransformPreview
                          ? transformedThumbnailPreview
                          : undefined) ?? imageToRenderSrc!
                      }
                    >
                      <div>
                        <Tooltip content={t('thumbnail.enlarge')}>
                          <Icon
                            name="zoom"
                            size={18}
                            className="cursor-pointer"
                          />
                        </Tooltip>
                      </div>
                    </PhotoView>
                  </ImageViewer>
                </div>
              ) : null}
            </div>
          )}
          {mediaFile?.type === 'video' &&
          showTrimmerLayout &&
          mediaFile.videoDuration ? (
            <div className="mt-4">
              <VideoTrimmerTimeline
                id="video-trimmer-1"
                waveform={waveform}
                ref={trimmerRef}
                duration={mediaFile.videoDuration}
                onScrubStart={beginTimelineInteraction}
                onScrubEnd={endTimelineInteraction}
                onCursorDragStart={beginTimelineInteraction}
                onCursorDragEnd={endTimelineInteraction}
                onActionResizeStart={beginTimelineInteraction}
                onActionResizeEnd={endTimelineInteraction}
                showWatermarkTrack={Boolean(
                  shouldWatermarkVideo &&
                    !isAudioFile &&
                    !isAudioOutput &&
                    !isAudioExtension(mediaFile.config.convertToExtension),
                )}
                {...(watermarkVideoConfig?.timeRanges
                  ? {
                      initialWatermarkActions:
                        watermarkVideoConfig.timeRanges as TimelineAction[],
                    }
                  : {})}
                {...(trimConfig
                  ? {
                      initialTrimActions: trimConfig as TimelineAction[],
                    }
                  : {})}
                onActionResizing={(data) => {
                  seekTimelinePreview(
                    data.dir === 'left' ? data.start : data.end,
                  )
                }}
                onClickTimeArea={() => true}
                onClickActionOnly={(_, { time }) => {
                  setTimelineTime(time)
                }}
                onEditorDataChange={(data) => {
                  pendingTimelineDataRef.current = data
                  if (trimConfigSetDebounceRef.current) {
                    clearTimeout(trimConfigSetDebounceRef.current)
                  }
                  trimConfigSetDebounceRef.current = setTimeout(() => {
                    flushPendingTimelineData()
                  }, 150)
                }}
              />
            </div>
          ) : null}
        </div>
      </div>
      {showTransformerLayout ? (
        <div
          data-tint-overlay=""
          className="absolute top-0 right-0 bottom-0 left-0 w-full h-full m-auto z-[30] p-4 bg-white1 dark:bg-black1 flex flex-col"
        >
          <MediaTransformer mediaIndex={mediaIndex} />
        </div>
      ) : null}
    </>
  )
}

function MediaThumbnail(props: MediaThumbnailProps) {
  if (props.mediaIndex < 0) return null
  return <MediaThumbnailContent {...props} />
}

export default MediaThumbnail
