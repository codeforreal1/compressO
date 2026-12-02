import { PopoverContent, PopoverTrigger } from '@heroui/react'
import {
  Timeline,
  TimelineEditor,
  TimelineState,
} from '@xzdarcy/react-timeline-editor'
import {
  TimelineAction,
  TimelineEffect,
  TimelineRow,
} from '@xzdarcy/timeline-engine'
import { cloneDeep } from 'lodash'
import {
  FC,
  ForwardedRef,
  forwardRef,
  memo,
  useCallback,
  useEffect,
  useRef,
  useState,
} from 'react'
import { Trans } from 'react-i18next'

import TimeInput from '@/components/TimeInput'
import {
  BoundaryRowActionRender,
  ScaleRender,
  TimelineHoverOverlay,
} from '@/components/Timeline'
import TimeScrubber from '@/components/TimeScrubber'
import { t } from '@/i18n'
import type { WaveformData } from '@/types/waveform'
import { isOverlayOpen, isTextEntryElement } from '@/utils/keyboard'
import Button from '../../components/Button'
import Code from '../../components/Code'
import Icon from '../../components/Icon'
import Popover from '../../components/Popover'
import { TimelineScales } from '../../components/Timeline/useTimelineEngine'

export const rowIds = {
  videoBoundary: 'video-boundary',
  videoTrim: 'video-trim',
} as const

const effects = {
  effectVideoBoundary: {
    id: rowIds.videoBoundary,
  },
  effectVideoTrim: {
    id: rowIds.videoTrim,
  },
} satisfies Record<string, TimelineEffect>

const generateActionId = () =>
  `trim_action_${Date.now()}_${Math.random().toString(36).substring(2, 11)}`

/**
 * Updates the minStart and maxEnd constraints for all trim actions to prevent overlaps while allowing movement within available left/right space
 */
const updateActionConstraints = (
  actions: TimelineAction[],
  videoDuration: number,
): TimelineAction[] => {
  const sortedActions = [...actions].sort((a, b) => a.start - b.start)

  return sortedActions.map((action, index) => {
    const leftNeighbor = index > 0 ? sortedActions[index - 1] : null
    const rightNeighbor =
      index < sortedActions.length - 1 ? sortedActions[index + 1] : null

    const minStart = leftNeighbor ? leftNeighbor.end : 0
    const maxEnd = rightNeighbor ? rightNeighbor.start : videoDuration

    return {
      ...action,
      minStart,
      maxEnd,
    }
  })
}

const getDefaultEditorData = ({
  duration,
  trimActions,
}: {
  duration: number
  trimActions?: TimelineAction[]
}): TimelineRow[] => {
  const defaultTrimActions =
    trimActions && trimActions.length > 0
      ? cloneDeep(trimActions)
      : [
          {
            id: generateActionId(),
            start: 0,
            minStart: 0,
            end: duration,
            maxEnd: duration,
            effectId: effects.effectVideoTrim.id,
            movable: true,
          },
        ]
  return [
    {
      id: rowIds.videoBoundary,
      rowHeight: 22,
      actions: [
        {
          id: 'action0',
          start: 0,
          minStart: 0,
          end: duration,
          maxEnd: duration,
          effectId: effects.effectVideoBoundary.id,
          movable: false,
          disable: true,
          flexible: false,
        },
      ],
    },
    {
      id: rowIds.videoTrim,
      actions: defaultTrimActions,
    },
  ]
}

export const scales: TimelineScales = {
  scale: 1,
  scaleWidth: 80,
  startLeft: 20,
} as const

export const TrimRowActionRenderer: FC<{
  action: TimelineAction
  row: TimelineRow
  onSplit?: (actionId: string, splitTime: number) => void
  onClick?: (actionId: string) => void
  isSelected?: boolean
}> = ({ action, onSplit, onClick, isSelected = false }) => {
  const handleSplitClick = (e: React.MouseEvent) => {
    e.stopPropagation()
    if (e.detail === 1) {
      onClick?.(action.id)
    } else if (e.detail === 2) {
      const rect = e.currentTarget.getBoundingClientRect()
      const clickX = e.clientX - rect.left
      const clickRatio = clickX / rect.width
      const splitTime = action.start + (action.end - action.start) * clickRatio
      onSplit?.(action.id, splitTime)
    }
  }

  return (
    <div
      className={`flex justify-center items-center h-7 rounded-lg cursor-pointer group relative bg-primary`}
      onClick={handleSplitClick}
    >
      <div className="text-center text-white1">{`${(
        action.end - action.start
      ).toFixed(2)}s`}</div>
      <div className="absolute inset-0 border-2 border-white/30 opacity-0 group-hover:opacity-100 rounded-lg pointer-events-none" />
      {isSelected ? (
        <>
          <div className="absolute inset-0 bg-black/20 dark:bg-white/20 rounded-lg pointer-events-none border-2 border-black1 dark:border-white1" />
        </>
      ) : null}
    </div>
  )
}

export interface VideoTrimmerTimelineProps
  extends Omit<TimelineEditor, 'editorData' | 'effects'> {
  id: string
  duration: number
  initialTrimActions?: TimelineAction[]
  waveform?: WaveformData | null
  onChange?: (data: TimelineRow[]) => void
  onEditorDataChange?: (data: TimelineRow[]) => void
  /** A time-field scrub drag started; used to hold playback paused until it ends */
  onScrubStart?: () => void
  /** The time-field scrub drag ended */
  onScrubEnd?: () => void
}

export interface VideoTrimmerTimelineRef extends TimelineState {}

const TRIM_INSTRUCTIONS_HIDDEN_KEY = 'video-trimmer-instructions-hidden'

/** The shortest track that can be made by typing its start or end */
const MIN_TRACK_DURATION = 0.1

const VideoTrimmerTimeline = forwardRef(
  (
    {
      id,
      duration,
      initialTrimActions,
      waveform,
      style,
      onChange,
      onEditorDataChange,
      onScrubStart,
      onScrubEnd,
      ...props
    }: VideoTrimmerTimelineProps,
    forwardedRef: ForwardedRef<VideoTrimmerTimelineRef>,
  ) => {
    const timelineRef = useRef<TimelineState | null>(null)
    const setTimelineRef = useCallback(
      (instance: TimelineState | null) => {
        timelineRef.current = instance
        if (typeof forwardedRef === 'function') {
          forwardedRef(instance)
        } else if (forwardedRef) {
          forwardedRef.current = instance
        }
      },
      [forwardedRef],
    )
    const [editorData, setEditorData] = useState<TimelineRow[]>(() =>
      getDefaultEditorData({ duration, trimActions: initialTrimActions }),
    )
    const [selectedActionId, setSelectedActionId] = useState<string | null>(
      null,
    )
    const [areInstructionsHidden, setAreInstructionsHidden] = useState(() => {
      if (typeof window !== 'undefined') {
        return localStorage.getItem(TRIM_INSTRUCTIONS_HIDDEN_KEY) === 'true'
      }
      return false
    })

    const updateEditorDataWithConstraints = useCallback(
      (newData: TimelineRow[] | ((prev: TimelineRow[]) => TimelineRow[])) => {
        setEditorData((prevData) => {
          const updatedData =
            typeof newData === 'function' ? newData(prevData) : newData

          return updatedData.map((row) => {
            if (row.id === rowIds.videoTrim) {
              return {
                ...row,
                actions: updateActionConstraints(row.actions, duration),
              }
            }
            return row
          })
        })
      },
      [duration],
    )

    /** Brings a time into view, so a time typed far along a long video is not left off screen */
    const revealTime = useCallback((time: number) => {
      const timeline = timelineRef.current
      if (!timeline?.target) return
      const left = time * (scales.scaleWidth / scales.scale) + scales.startLeft
      timeline.setScrollLeft(
        Math.max(0, left - timeline.target.clientWidth / 2),
      )
    }, [])

    const seekToTime = useCallback(
      (time: number) => {
        const clamped = Math.min(Math.max(time, 0), duration)
        if (!timelineRef.current) return
        timelineRef.current.setTime(clamped)
        revealTime(clamped)
      },
      [duration, revealTime],
    )

    const selectedAction =
      selectedActionId == null
        ? null
        : (editorData
            .find((row) => row.id === rowIds.videoTrim)
            ?.actions.find((action) => action.id === selectedActionId) ?? null)

    const handleTrackBoundaryChange = useCallback(
      (boundary: 'start' | 'end', time: number) => {
        if (!selectedAction) return

        const minStart = selectedAction.minStart ?? 0
        const maxEnd = selectedAction.maxEnd ?? duration
        const start =
          boundary === 'start'
            ? Math.min(
                Math.max(time, minStart),
                Math.max(minStart, selectedAction.end - MIN_TRACK_DURATION),
              )
            : selectedAction.start
        const end =
          boundary === 'end'
            ? Math.min(
                Math.max(
                  time,
                  Math.min(maxEnd, selectedAction.start + MIN_TRACK_DURATION),
                ),
                maxEnd,
              )
            : selectedAction.end

        if (start === selectedAction.start && end === selectedAction.end) return

        updateEditorDataWithConstraints((prevData) =>
          prevData.map((row) =>
            row.id === rowIds.videoTrim
              ? {
                  ...row,
                  actions: row.actions.map((action) =>
                    action.id === selectedAction.id
                      ? { ...action, start, end }
                      : action,
                  ),
                }
              : row,
          ),
        )
        seekToTime(boundary === 'start' ? start : end)
      },
      [duration, selectedAction, seekToTime, updateEditorDataWithConstraints],
    )

    const handleSplitAction = useCallback(
      (actionId: string, splitTime: number) => {
        updateEditorDataWithConstraints((prevData) =>
          prevData.map((row) => {
            if (row.id === rowIds.videoTrim) {
              const actionToSplit = row.actions.find((a) => a.id === actionId)
              if (!actionToSplit) return row

              const minSplitSize = 0.5
              if (
                splitTime - actionToSplit.start < minSplitSize ||
                actionToSplit.end - splitTime < minSplitSize
              ) {
                return row
              }

              const leftAction: TimelineAction = {
                ...actionToSplit,
                id: generateActionId(),
                end: splitTime,
              }
              const rightAction: TimelineAction = {
                ...actionToSplit,
                id: generateActionId(),
                start: splitTime,
              }

              const newActions = row.actions.flatMap((action) =>
                action.id === actionId ? [leftAction, rightAction] : [action],
              )

              setSelectedActionId(null)

              return { ...row, actions: newActions }
            }
            return row
          }),
        )
      },
      [updateEditorDataWithConstraints],
    )

    const handleDeleteAction = useCallback(
      (actionId: string) => {
        if (!actionId) return

        const trimRow = editorData.find((row) => row.id === rowIds.videoTrim)
        const canDelete = trimRow && trimRow.actions.length > 1

        if (!canDelete) {
          return
        }

        updateEditorDataWithConstraints((prevData) =>
          prevData.map((row) => {
            if (row.id === rowIds.videoTrim) {
              if (row.actions.length > 1) {
                const newActions = row.actions.filter(
                  (action) => action.id !== actionId,
                )

                setSelectedActionId(null)

                return { ...row, actions: newActions }
              }
            }
            return row
          }),
        )
      },
      [editorData, updateEditorDataWithConstraints],
    )

    const handleInsertNewAction = useCallback(
      (row: TimelineRow, time: number) => {
        if (row.id !== rowIds.videoTrim) return

        const clickedAction = row.actions.find(
          (action) => time >= action.start && time <= action.end,
        )
        if (clickedAction) {
          return
        }

        const sortedActions = [...row.actions].sort((a, b) => a.start - b.start)

        let leftBoundary = 0
        let rightBoundary = duration

        for (const action of sortedActions) {
          if (action.end <= time) {
            leftBoundary = action.end
          } else if (action.start >= time) {
            rightBoundary = action.start
            break
          }
        }

        const defaultActionDuration = 0.3

        const availableSpace = rightBoundary - leftBoundary
        if (availableSpace < defaultActionDuration) {
          return
        }

        let newActionStart = time - defaultActionDuration / 2
        let newActionEnd = newActionStart + defaultActionDuration

        if (newActionEnd > rightBoundary) {
          newActionEnd = rightBoundary
          newActionStart = rightBoundary - defaultActionDuration
        }

        if (newActionStart < leftBoundary) {
          newActionStart = leftBoundary
          newActionEnd = leftBoundary + defaultActionDuration
        }
        updateEditorDataWithConstraints((prevData) =>
          prevData.map((r) => {
            if (r.id === rowIds.videoTrim) {
              const newAction: TimelineAction = {
                id: generateActionId(),
                start: newActionStart,
                end: newActionEnd,
                effectId: effects.effectVideoTrim.id,
                movable: true,
              }
              return { ...r, actions: [...r.actions, newAction] }
            }
            return r
          }),
        )
      },
      [duration, updateEditorDataWithConstraints],
    )

    const handleSplitAtCursor = useCallback(() => {
      const splitTime = timelineRef.current?.getTime?.()
      if (splitTime == null || Number.isNaN(splitTime)) return

      const trimRow = editorData.find((row) => row.id === rowIds.videoTrim)
      const actionAtCursor = trimRow?.actions.find(
        (action) => splitTime > action.start && splitTime < action.end,
      )
      if (!actionAtCursor) return

      handleSplitAction(actionAtCursor.id, splitTime)
    }, [editorData, handleSplitAction])

    useEffect(() => {
      function handleKeyDown(evt: KeyboardEvent) {
        if (
          evt.metaKey ||
          evt.ctrlKey ||
          evt.altKey ||
          evt.repeat ||
          isTextEntryElement(evt.target as HTMLElement | null) ||
          isOverlayOpen()
        ) {
          return
        }
        if (evt.key === 'Backspace' || evt.key === 'Delete') {
          if (selectedActionId) {
            evt.preventDefault()
            handleDeleteAction(selectedActionId)
          }
        } else if (evt.key.toLowerCase() === 'c') {
          evt.preventDefault()
          handleSplitAtCursor()
        }
      }
      window.addEventListener('keydown', handleKeyDown)
      return () => {
        window.removeEventListener('keydown', handleKeyDown)
      }
    }, [handleDeleteAction, handleSplitAtCursor, selectedActionId])

    useEffect(() => {
      onEditorDataChange?.(editorData)
    }, [editorData, onEditorDataChange])

    const instructions = !areInstructionsHidden ? (
      <Popover showArrow backdrop="opaque" offset={10} placement="top">
        <PopoverTrigger>
          <Button size="sm">
            {t('trim.instructions')}
            <Icon name="info" />
          </Button>
        </PopoverTrigger>
        <PopoverContent>
          <div className="p-2">
            <p className="text-md mb-1">{t('trim.controls')}</p>
            <p className="text-xs">- {t('trim.select')}</p>
            <p className="text-xs">- {t('trim.timeInputHint')}</p>
            <p className="text-xs">- {t('trim.editTrackTimes')}</p>
            <p className="text-xs">- {t('trim.split')}</p>
            <p className="text-xs">
              -{' '}
              <Trans
                i18nKey="trim.splitAtCursor"
                components={{
                  key: (
                    <Code size="sm" className="text-xs py-0 px-1">
                      C
                    </Code>
                  ),
                }}
              />
            </p>
            <p className="text-xs">- {t('trim.add')}</p>
            <p className="text-xs">
              -{' '}
              <Trans
                i18nKey="trim.delete"
                components={{
                  key: (
                    <Code size="sm" className="text-xs py-0 px-1">
                      Delete
                    </Code>
                  ),
                }}
              />
            </p>
            <Button
              size="sm"
              fullWidth
              variant="flat"
              color="danger"
              className="mt-2"
              onClick={() => {
                setAreInstructionsHidden(true)
                localStorage.setItem(TRIM_INSTRUCTIONS_HIDDEN_KEY, 'true')
              }}
            >
              {t('trim.hideInstructions')}
            </Button>
          </div>
        </PopoverContent>
      </Popover>
    ) : null

    return (
      <div className="compact-timeline group relative w-full">
        <Timeline
          key={id}
          ref={setTimelineRef}
          editorData={editorData}
          effects={effects}
          autoScroll
          rowHeight={28}
          scaleWidth={scales.scaleWidth}
          scale={scales.scale}
          startLeft={scales.startLeft}
          style={{
            width: '100%',
            height: '86px',
            borderRadius: '10px',
            ...(style ?? {}),
          }}
          getActionRender={(action, row) => {
            if (action.effectId === effects.effectVideoBoundary.id) {
              return (
                <BoundaryRowActionRender
                  action={action}
                  row={row}
                  waveform={waveform}
                />
              )
            } else if (action.effectId === effects.effectVideoTrim.id) {
              return (
                <TrimRowActionRenderer
                  action={action}
                  row={row}
                  onSplit={handleSplitAction}
                  onClick={setSelectedActionId}
                  isSelected={selectedActionId === action.id}
                />
              )
            }
          }}
          getScaleRender={(scale) => <ScaleRender scale={scale} />}
          {...props}
          onDoubleClickRow={(_, { row, time }) =>
            handleInsertNewAction(row, time)
          }
          onChange={(data) => {
            onChange?.(data)
            updateEditorDataWithConstraints(data)
          }}
        />
        <TimelineHoverOverlay>
          <TimeScrubber
            duration={duration}
            onSeek={seekToTime}
            onScrubStart={onScrubStart}
            onScrubEnd={onScrubEnd}
            isOverlay
          >
            {selectedAction ? (
              <div className="flex items-center gap-2">
                <span className="text-xs text-gray-600 dark:text-gray-400">
                  {t('trim.selectedTrack')}
                </span>
                <span className="text-xs text-gray-600 dark:text-gray-400">
                  {t('trim.trackStart')}
                </span>
                <TimeInput
                  key={`${selectedAction.id}-start`}
                  value={selectedAction.start}
                  max={duration}
                  onChange={(time) => handleTrackBoundaryChange('start', time)}
                  aria-label={t('trim.trackStart')}
                  className={duration >= 60 * 60 ? 'w-[124px]' : 'w-[108px]'}
                  onScrubStart={onScrubStart}
                  onScrubEnd={onScrubEnd}
                />
                <span className="text-xs text-gray-600 dark:text-gray-400">
                  {t('trim.trackEnd')}
                </span>
                <TimeInput
                  key={`${selectedAction.id}-end`}
                  value={selectedAction.end}
                  max={duration}
                  onChange={(time) => handleTrackBoundaryChange('end', time)}
                  aria-label={t('trim.trackEnd')}
                  className={duration >= 60 * 60 ? 'w-[124px]' : 'w-[108px]'}
                  onScrubStart={onScrubStart}
                  onScrubEnd={onScrubEnd}
                />
              </div>
            ) : null}
          </TimeScrubber>
        </TimelineHoverOverlay>
        {instructions ? (
          <div className="absolute right-0 top-0 z-30">{instructions}</div>
        ) : null}
      </div>
    )
  },
)

export default memo(VideoTrimmerTimeline)
