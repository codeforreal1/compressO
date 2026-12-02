import React, { useState } from 'react'
import { useTranslation } from 'react-i18next'

import TimeInput from '@/components/TimeInput'
import { cn } from '@/utils/tailwind'

type TimeScrubberProps = {
  /** The video's duration, which the field and its scrub handles are clamped to */
  duration: number
  onSeek: (time: number) => void
  onScrubStart?: () => void
  onScrubEnd?: () => void
  /** Extra fields shown below the field, e.g. the selected trim track's start & end */
  children?: React.ReactNode
  /** Sits over the timeline, so the pill needs a more opaque, raised surface */
  isOverlay?: boolean
}

/**
 * A compact, pill-sized time scrubber: type a time, or drag either side of the field to scrub
 * with increasing speed. Always visible, so there is no extra state or reveal step.
 */
function TimeScrubber({
  duration,
  onSeek,
  onScrubStart,
  onScrubEnd,
  children,
  isOverlay,
}: TimeScrubberProps) {
  const { t } = useTranslation()
  const [jumpTime, setJumpTime] = useState(0)
  const showHours = duration >= 60 * 60

  const handleSeek = (time: number) => {
    setJumpTime(time)
    onSeek(time)
  }

  if (!(duration > 0)) return null

  return (
    <div className="w-full">
      <div className="flex min-h-8 items-center justify-center">
        <div
          className={cn(
            'flex h-5 min-h-5 items-center justify-center rounded-full px-1',
            'transition-shadow focus-within:ring-2 focus-within:ring-primary/35',
            isOverlay
              ? 'border border-zinc-200/90 bg-white shadow-md dark:border-zinc-700 dark:bg-zinc-900'
              : [
                  'border border-zinc-200/80 bg-white/55',
                  'shadow-[inset_0_1px_0_rgba(255,255,255,0.7)]',
                  'dark:border-zinc-700/70 dark:bg-white/[0.04]',
                  'dark:shadow-[inset_0_1px_0_rgba(255,255,255,0.08)]',
                ],
          )}
        >
          <TimeInput
            isBorderless
            value={jumpTime}
            max={duration}
            onChange={handleSeek}
            aria-label={t('trim.jumpTo')}
            className={showHours ? 'w-[102px]' : 'w-[82px]'}
            onScrubStart={onScrubStart}
            onScrubEnd={onScrubEnd}
          />
        </div>
      </div>
      {children ? (
        <div className="flex flex-wrap items-center justify-center gap-x-5 gap-y-2 px-1 pt-2">
          {children}
        </div>
      ) : null}
    </div>
  )
}

export default TimeScrubber
