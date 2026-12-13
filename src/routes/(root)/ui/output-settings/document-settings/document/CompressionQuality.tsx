import { AnimatePresence, motion } from 'framer-motion'
import { useTranslation } from 'react-i18next'

import Slider from '@/components/Slider'
import Switch from '@/components/Switch'
import ToggleSection from '@/components/ToggleSection'
import { useSyncState } from '@/hooks/useSyncState'
import { documentConfigInitialState } from '@/routes/(root)/-state'
import { isDocumentImageExtension } from '@/types/compression'
import { slideDownTransition } from '@/utils/animation'
import TargetSize, { estimateDefaultDocumentTargetSizeKB } from './TargetSize'
import { useDocumentConfig } from '../-useDocumentConfig'

type CompressionQualityProps = {
  mediaIndex: number
}

function QualitySettings({ mediaIndex }: CompressionQualityProps) {
  const { t } = useTranslation()
  const { config, shouldDisableInput, updateConfig } =
    useDocumentConfig(mediaIndex)

  const [quality, setQuality] = useSyncState<number>({
    globalValue: config.quality,
    setGlobalValue: (value) =>
      updateConfig((draft) => {
        draft.quality = value
      }),
    defaultValue: documentConfigInitialState.quality,
    debounceMs: 500,
  })

  return (
    <>
      <Switch
        isSelected={config.isLossless}
        onValueChange={(isSelected) =>
          updateConfig((draft) => {
            draft.isLossless = isSelected
          })
        }
        isDisabled={shouldDisableInput}
      >
        <p className="text-gray-600 dark:text-gray-400 text-sm mr-2 w-full">
          {t('quality.lossless')}
        </p>
      </Switch>
      <AnimatePresence mode="wait">
        {!config.isLossless ? (
          <motion.div {...slideDownTransition}>
            <Slider
              label={t('quality.title')}
              aria-label={t('quality.title')}
              marks={[
                { value: 1, label: t('svg.levels.low') },
                { value: 50, label: t('svg.levels.medium') },
                { value: 100, label: t('svg.levels.high') },
              ]}
              minValue={1}
              maxValue={100}
              className="mb-3 mt-2 mx-auto"
              classNames={{
                mark: 'text-[11px] mt-2',
                label: 'text-xs',
              }}
              getValue={(value) => {
                const val = Array.isArray(value) ? value[0] : +value
                return val < 50
                  ? t('svg.levels.low')
                  : val >= 50 && val < 99
                    ? t('svg.levels.medium')
                    : t('svg.levels.high')
              }}
              renderValue={() => (
                <p className="text-primary text-xs">{quality}%</p>
              )}
              value={quality}
              onChange={(value) => {
                if (typeof value === 'number') setQuality(value)
              }}
              isDisabled={config.isLossless || shouldDisableInput}
            />
          </motion.div>
        ) : null}
      </AnimatePresence>
    </>
  )
}

/** Compresses a PDF by quality (or losslessly), or iteratively fits within a target file size */
function CompressionQuality({ mediaIndex }: CompressionQualityProps) {
  const { t } = useTranslation()
  const {
    documentItem,
    config,
    shouldDisableInput,
    updateConfig,
    isMergeBatch,
  } = useDocumentConfig(mediaIndex)

  // Target size is one output's size: image export & split pages are one file per page, so only
  // quality is shown (& used) there. Merge PDFs ignores split & merges whole PDFs, so it keeps the
  // size option. Turning split on also turns target size off (see PageSelection)
  if (
    isDocumentImageExtension(config.convertToExtension) ||
    (!isMergeBatch && Boolean(config.shouldSelectPages && config.splitPages))
  ) {
    return <QualitySettings mediaIndex={mediaIndex} />
  }

  return (
    <ToggleSection
      aria-label={t('targetSize.mode')}
      options={[
        {
          value: 'quality',
          label: t('targetSize.modes.quality'),
          content: <QualitySettings mediaIndex={mediaIndex} />,
        },
        {
          value: 'size',
          label: t('targetSize.modes.size'),
          content: <TargetSize mediaIndex={mediaIndex} />,
        },
      ]}
      value={config.shouldUseTargetSize ? 'size' : 'quality'}
      onChange={(mode) =>
        updateConfig((draft) => {
          draft.shouldUseTargetSize = mode === 'size'
          if (
            mode === 'size' &&
            documentItem &&
            (draft.targetSizeInKB == null ||
              draft.targetSizeInKB ===
                documentConfigInitialState.targetSizeInKB)
          ) {
            draft.targetSizeInKB = estimateDefaultDocumentTargetSizeKB(
              documentItem.sizeInBytes,
              documentItem.documentInfoRaw?.imageCount,
            )
          }
        })
      }
      isDisabled={shouldDisableInput}
    />
  )
}

export default CompressionQuality
