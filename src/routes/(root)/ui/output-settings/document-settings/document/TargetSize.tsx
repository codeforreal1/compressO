import { useState } from 'react'
import { useTranslation } from 'react-i18next'

import StepperInput from '@/components/StepperInput'
import UnitSwitch from '@/components/UnitSwitch'
import { useSyncState } from '@/hooks/useSyncState'
import { KB_PER_MB } from '@/utils/imageTargetSize'
import { useDocumentConfig } from '../-useDocumentConfig'

const DEFAULT_DOCUMENT_TARGET_SIZE_IN_KB = 1000
const MIN_DOCUMENT_TARGET_SIZE_IN_KB = 10
const MAX_DOCUMENT_TARGET_SIZE_IN_KB = 1000 * KB_PER_MB
const STEP_KB = 50
const STEP_MB = 0.5

/** Instant default target size heuristic (in decimal KB) for a single PDF based on size and image count. */
export function estimateDefaultDocumentTargetSizeKB(
  sizeInBytes?: number | null,
  imageCount?: number | null,
): number {
  if (!sizeInBytes || sizeInBytes <= 0) {
    return DEFAULT_DOCUMENT_TARGET_SIZE_IN_KB
  }
  const origKB = sizeInBytes / 1000
  const ratio = imageCount && imageCount > 0 ? 0.35 : 0.7
  const rawKB = origKB * ratio
  const step = rawKB >= KB_PER_MB ? 500 : rawKB >= 200 ? 50 : 10
  const rounded = Math.round(rawKB / step) * step
  const maxKB = Math.max(
    MIN_DOCUMENT_TARGET_SIZE_IN_KB,
    Math.floor(origKB * 0.9),
  )
  return Math.min(
    maxKB,
    Math.max(MIN_DOCUMENT_TARGET_SIZE_IN_KB, rounded || step),
  )
}

type TargetSizeProps = {
  mediaIndex: number
}

function TargetSize({ mediaIndex }: TargetSizeProps) {
  const { t } = useTranslation()
  const { config, shouldDisableInput, updateConfig } =
    useDocumentConfig(mediaIndex)

  const [targetSize, setTargetSize] = useSyncState<number>({
    globalValue: config.targetSizeInKB,
    setGlobalValue: (value) =>
      updateConfig((draft) => {
        draft.targetSizeInKB = value
      }),
    defaultValue: DEFAULT_DOCUMENT_TARGET_SIZE_IN_KB,
    debounceMs: 0,
  })

  const [isInMB, setIsInMB] = useState(() => targetSize >= KB_PER_MB)
  const unitScale = isInMB ? KB_PER_MB : 1

  return (
    <div>
      <StepperInput
        aria-label={t('targetSize.size')}
        decreaseLabel={t('common.decrease')}
        increaseLabel={t('common.increase')}
        value={targetSize / unitScale}
        minValue={MIN_DOCUMENT_TARGET_SIZE_IN_KB / unitScale}
        maxValue={MAX_DOCUMENT_TARGET_SIZE_IN_KB / unitScale}
        step={isInMB ? STEP_MB : STEP_KB}
        decimals={isInMB ? 2 : 0}
        unit={
          <UnitSwitch
            units={['KB', 'MB']}
            isLarger={isInMB}
            onToggle={() => setIsInMB((value) => !value)}
            aria-label={t('targetSize.switchUnit', {
              unit: isInMB ? 'KB' : 'MB',
            })}
            disabled={shouldDisableInput}
          />
        }
        onChange={(value) => setTargetSize(Math.round(value * unitScale))}
        isDisabled={shouldDisableInput}
      />
    </div>
  )
}

export default TargetSize
