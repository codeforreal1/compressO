import {
  type PointerEvent as ReactPointerEvent,
  useEffect,
  useRef,
  useState,
} from 'react'

import Icon from '@/components/Icon'
import TextInput from '@/components/TextInput'
import { formatDuration, parseTimecode } from '@/utils/string'
import { cn } from '@/utils/tailwind'
import { getScrubbedSeconds } from '@/utils/timeScrub'

type TimeInputProps = {
  /** The time in seconds */
  value: number
  /** The largest time that can be entered, also setting the format (hours are shown when needed) */
  max: number
  /** Called with the entered time in seconds, once it is valid and within the limits */
  onChange: (seconds: number) => void
  'aria-label': string
  isDisabled?: boolean
  /** Fits inside another pill-like surface: no border, fill or padding of its own */
  isBorderless?: boolean
  className?: string
  /** A scrub drag started; used to pause playback until it ends */
  onScrubStart?: () => void
  /** The scrub drag ended */
  onScrubEnd?: () => void
}

type ScrubState = {
  pointerId: number
  startX: number
  startValue: number
}

/**
 * A time field shown as `MM:SS.CC` (or `HH:MM:SS.CC` for long media), which also accepts a time
 * typed as seconds (`75`), minutes and seconds (`1:15`) or hours, minutes and seconds
 * (`01:02:03.5`). Enter or leaving the field applies it; Escape cancels the edit. The icons at its
 * sides scrub the time when dragged horizontally, faster the farther they are dragged.
 */
function TimeInput({
  value,
  max,
  onChange,
  isDisabled,
  isBorderless,
  className,
  onScrubStart,
  onScrubEnd,
  'aria-label': ariaLabel,
}: TimeInputProps) {
  // The text typed, kept apart from the value so a full time can be typed before it is applied
  const [draft, setDraft] = useState<string | null>(null)
  const draftRef = useRef<string | null>(null)
  const scrubRef = useRef<ScrubState | null>(null)

  const updateDraft = (text: string) => {
    draftRef.current = text
    setDraft(text)
  }

  const commit = () => {
    const text = draftRef.current
    if (text == null) return
    draftRef.current = null
    setDraft(null)

    const parsed = parseTimecode(text)
    if (parsed == null) return
    const next = Math.min(Math.max(parsed, 0), max)
    onChange(next)
  }

  const cancel = () => {
    draftRef.current = null
    setDraft(null)
  }

  const stopScrubbing = (target: HTMLElement, pointerId?: number) => {
    const scrub = scrubRef.current
    if (!scrub || (pointerId != null && scrub.pointerId !== pointerId)) return

    scrubRef.current = null
    document.body.style.cursor = ''
    document.body.style.userSelect = ''
    if (target.hasPointerCapture(scrub.pointerId)) {
      target.releasePointerCapture(scrub.pointerId)
    }
    onScrubEnd?.()
  }

  // Stops any scrubbing styles if the field goes away while it is dragged
  useEffect(
    () => () => {
      scrubRef.current = null
      document.body.style.cursor = ''
      document.body.style.userSelect = ''
    },
    [],
  )

  const handleScrubStart = (event: ReactPointerEvent<HTMLSpanElement>) => {
    if (isDisabled) return
    event.preventDefault()
    event.currentTarget.setPointerCapture(event.pointerId)
    scrubRef.current = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startValue: value,
    }
    // The dragged value is shown instead of a half-typed time
    draftRef.current = null
    setDraft(null)
    document.body.style.cursor = 'ew-resize'
    document.body.style.userSelect = 'none'
    onScrubStart?.()
  }

  const handleScrubMove = (event: ReactPointerEvent<HTMLSpanElement>) => {
    const scrub = scrubRef.current
    if (!scrub || scrub.pointerId !== event.pointerId) return

    const next = Math.min(
      Math.max(
        scrub.startValue + getScrubbedSeconds(event.clientX - scrub.startX),
        0,
      ),
      max,
    )
    onChange(next)
  }

  const handleScrubEnd = (event: ReactPointerEvent<HTMLSpanElement>) => {
    stopScrubbing(event.currentTarget, event.pointerId)
  }

  const scrubHandleProps = {
    'aria-hidden': true,
    onPointerDown: handleScrubStart,
    onPointerMove: handleScrubMove,
    onPointerUp: handleScrubEnd,
    onPointerCancel: handleScrubEnd,
    onLostPointerCapture: handleScrubEnd,
  } as const
  const scrubHandleClassName = cn(
    'absolute inset-y-1 z-10 flex cursor-ew-resize touch-none select-none items-center justify-center rounded text-zinc-500 opacity-0 transition-opacity group-hover:opacity-100 hover:bg-zinc-200/70 dark:text-zinc-400 dark:hover:bg-white/10',
    isBorderless ? 'w-3.5' : 'w-4',
  )
  const scrubHandleIconSize = isBorderless ? 12 : 14

  return (
    <div className={cn('group relative', className)}>
      <TextInput
        aria-label={ariaLabel}
        radius="full"
        value={
          draft ??
          formatDuration(value, {
            enableHoursWhenZero: max >= 60 * 60,
          })
        }
        onValueChange={updateDraft}
        onFocus={(event) => event.currentTarget.select()}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === 'Enter') {
            event.preventDefault()
            commit()
            event.currentTarget.blur()
          } else if (event.key === 'Escape') {
            event.preventDefault()
            cancel()
            event.currentTarget.blur()
          }
        }}
        spellCheck="false"
        isDisabled={isDisabled}
        className="w-full"
        classNames={{
          inputWrapper: isBorderless
            ? 'h-5 min-h-5 px-0 border-0 bg-transparent shadow-none data-[hover=true]:bg-transparent group-data-[focus=true]:bg-transparent dark:data-[hover=true]:bg-transparent dark:group-data-[focus=true]:bg-transparent'
            : 'h-8 min-h-8',
          input: cn('text-center tabular-nums', isBorderless && 'text-[11px]'),
        }}
      />
      {!isDisabled ? (
        <>
          <span
            {...scrubHandleProps}
            className={cn(scrubHandleClassName, 'left-0.5')}
          >
            <Icon name="dragHorizontal" size={scrubHandleIconSize} />
          </span>
          <span
            {...scrubHandleProps}
            className={cn(scrubHandleClassName, 'right-0.5')}
          >
            <Icon name="dragHorizontal" size={scrubHandleIconSize} />
          </span>
        </>
      ) : null}
    </div>
  )
}

export default TimeInput
