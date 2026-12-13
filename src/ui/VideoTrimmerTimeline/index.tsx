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
  watermarkTrim: 'watermark-trim',
} as const

const effects = {
  effectVideoBoundary: {
    id: rowIds.videoBoundary,
  },
  effectVideoTrim: {
    id: rowIds.videoTrim,
  },
  effectWatermarkTrim: {
    id: rowIds.watermarkTrim,
  },
} satisfies Record<string, TimelineEffect>

const isEditableTrackRowId = (rowId: string) =>
  rowId === rowIds.videoTrim || rowId === rowIds.watermarkTrim

const effectIdForRow = (rowId: string) =>
  rowId === rowIds.watermarkTrim
    ? effects.effectWatermarkTrim.id
    : effects.effectVideoTrim.id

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

const buildTrackActions = (
  duration: number,
  actions: readonly TimelineAction[] | undefined,
  effectId: string,
): TimelineAction[] => {
  const baseActions =
    actions && actions.length > 0
      ? cloneDeep(actions).map((action) => ({
          ...action,
          effectId,
          movable: true,
        }))
      : [
          {
            id: generateActionId(),
            start: 0,
            minStart: 0,
            end: duration,
            maxEnd: duration,
            effectId,
            movable: true,
          },
        ]
  return updateActionConstraints(baseActions, duration)
}

const buildWatermarkRow = (
  duration: number,
  actions: readonly TimelineAction[] | undefined,
): TimelineRow => ({
  id: rowIds.watermarkTrim,
  rowHeight: 34,
  classNames: ['watermark-trim-row'],
  actions: buildTrackActions(duration, actions, effects.effectWatermarkTrim.id),
})

const getDefaultEditorData = ({
  duration,
  trimActions,
  showWatermarkTrack,
  watermarkActions,
}: {
  duration: number
  trimActions?: readonly TimelineAction[]
  showWatermarkTrack?: boolean
  watermarkActions?: readonly TimelineAction[]
}): TimelineRow[] => {
  const rows: TimelineRow[] = [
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
      actions: buildTrackActions(
        duration,
        trimActions,
        effects.effectVideoTrim.id,
      ),
    },
  ]

  if (showWatermarkTrack) {
    rows.push(buildWatermarkRow(duration, watermarkActions))
  }

  return rows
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
}> = ({ action, row, onSplit, onClick, isSelected = false }) => {
  const isWatermark = row.id === rowIds.watermarkTrim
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
      className={`flex justify-center items-center h-7 rounded-lg cursor-pointer group relative ${
        isWatermark ? 'bg-purple-600 dark:bg-purple-500' : 'bg-primary'
      }`}
      onClick={handleSplitClick}
    >
      <div className="flex items-center justify-center gap-1 overflow-hidden px-1 text-center text-white1 text-xs">
        <Icon
          name={isWatermark ? 'image' : 'video'}
          size={12}
          className="shrink-0 opacity-85"
        />
        <span className="truncate">{`${(action.end - action.start).toFixed(
          2,
        )}s`}</span>
      </div>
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
  initialTrimActions?: readonly TimelineAction[]
  showWatermarkTrack?: boolean
  initialWatermarkActions?: readonly TimelineAction[]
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

const VideoTrimmerTimeline = forwardRef(
  (
    {
      id,
      duration,
      initialTrimActions,
      showWatermarkTrack = false,
      initialWatermarkActions,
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
    const initialWatermarkActionsRef = useRef(initialWatermarkActions)
    initialWatermarkActionsRef.current = initialWatermarkActions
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
      getDefaultEditorData({
        duration,
        trimActions: initialTrimActions,
        showWatermarkTrack,
        watermarkActions: initialWatermarkActions,
      }),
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
            if (isEditableTrackRowId(row.id)) {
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

    useEffect(() => {
      setEditorData((prevData) => {
        const watermarkRow = prevData.find(
          (row) => row.id === rowIds.watermarkTrim,
        )
        if (showWatermarkTrack && !watermarkRow) {
          return [
            ...prevData,
            buildWatermarkRow(duration, initialWatermarkActionsRef.current),
          ]
        }
        if (!showWatermarkTrack && watermarkRow) {
          if (
            selectedActionId &&
            watermarkRow.actions.some((a) => a.id === selectedActionId)
          ) {
            setSelectedActionId(null)
          }
          return prevData.filter((row) => row.id !== rowIds.watermarkTrim)
        }
        return prevData
      })
    }, [showWatermarkTrack, duration, selectedActionId])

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

    const handleSplitAction = useCallback(
      (actionId: string, splitTime: number) => {
        updateEditorDataWithConstraints((prevData) =>
          prevData.map((row) => {
            if (!isEditableTrackRowId(row.id)) return row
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
          }),
        )
      },
      [updateEditorDataWithConstraints],
    )

    const handleDeleteAction = useCallback(
      (actionId: string) => {
        if (!actionId) return

        const targetRow = editorData.find(
          (row) =>
            isEditableTrackRowId(row.id) &&
            row.actions.some((action) => action.id === actionId),
        )
        if (!targetRow || targetRow.actions.length <= 1) {
          return
        }

        updateEditorDataWithConstraints((prevData) =>
          prevData.map((row) => {
            if (row.id === targetRow.id && row.actions.length > 1) {
              const newActions = row.actions.filter(
                (action) => action.id !== actionId,
              )

              setSelectedActionId(null)

              return { ...row, actions: newActions }
            }
            return row
          }),
        )
      },
      [editorData, updateEditorDataWithConstraints],
    )

    const handleInsertNewAction = useCallback(
      (row: TimelineRow, time: number) => {
        if (!isEditableTrackRowId(row.id)) return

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
            if (r.id === row.id) {
              const newAction: TimelineAction = {
                id: generateActionId(),
                start: newActionStart,
                end: newActionEnd,
                effectId: effectIdForRow(r.id),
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

      const editableRows = editorData.filter((row) =>
        isEditableTrackRowId(row.id),
      )
      const selectedRow = selectedActionId
        ? editableRows.find((row) =>
            row.actions.some((action) => action.id === selectedActionId),
          )
        : undefined
      const searchRows = selectedRow
        ? [selectedRow, ...editableRows.filter((r) => r.id !== selectedRow.id)]
        : editableRows

      for (const row of searchRows) {
        const actionAtCursor = row.actions.find(
          (action) => splitTime > action.start && splitTime < action.end,
        )
        if (actionAtCursor) {
          handleSplitAction(actionAtCursor.id, splitTime)
          return
        }
      }
    }, [editorData, handleSplitAction, selectedActionId])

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
      <div className="w-full">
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
              height: showWatermarkTrack ? '124px' : '86px',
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
              } else if (
                action.effectId === effects.effectVideoTrim.id ||
                action.effectId === effects.effectWatermarkTrim.id
              ) {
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
            />
          </TimelineHoverOverlay>
          {instructions ? (
            <div className="absolute right-0 top-0 z-30">{instructions}</div>
          ) : null}
        </div>
        {showWatermarkTrack ? (
          <div className="flex items-center gap-3 text-[11px] text-zinc-600 dark:text-zinc-400 mt-1.5 px-1">
            <span className="inline-flex items-center gap-1.5">
              <span className="w-2.5 h-2.5 rounded-sm bg-primary inline-block" />
              {t('outputSettings.tabs.video')}
            </span>
            <span className="inline-flex items-center gap-1.5">
              <span className="w-2.5 h-2.5 rounded-sm bg-purple-600 dark:bg-purple-500 inline-block" />
              {t('watermark.title')}
            </span>
          </div>
        ) : null}
      </div>
    )
  },
)

export default memo(VideoTrimmerTimeline)
