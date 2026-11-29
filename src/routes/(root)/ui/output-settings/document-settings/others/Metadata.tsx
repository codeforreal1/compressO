import { AnimatePresence, motion } from 'framer-motion'
import { useTranslation } from 'react-i18next'

import Card from '@/components/Card'
import Switch from '@/components/Switch'
import TextInput from '@/components/TextInput'
import type { DocumentMetadataConfig } from '@/types/app'
import { isDocumentImageExtension } from '@/types/compression'
import { slideDownTransition } from '@/utils/animation'
import { useDocumentConfig } from '../-useDocumentConfig'

type MetadataProps = {
  mediaIndex: number
}

const METADATA_FIELDS: Array<keyof DocumentMetadataConfig> = [
  'title',
  'author',
  'subject',
  'keywords',
]

function Metadata({ mediaIndex }: MetadataProps) {
  const { t } = useTranslation()
  const { documentItem, config, shouldDisableInput, updateConfig } =
    useDocumentConfig(mediaIndex)
  const isDisabled =
    shouldDisableInput || isDocumentImageExtension(config.convertToExtension)

  return (
    <>
      <div className="flex items-center">
        <Switch
          isSelected={config.shouldStripMetadata}
          onValueChange={(isSelected) =>
            updateConfig((draft) => {
              draft.shouldStripMetadata = isSelected
            })
          }
          isDisabled={isDisabled}
        >
          <div className="flex justify-center items-center">
            <span className="text-gray-600 dark:text-gray-400 block mr-2 text-sm">
              {t('metadata.strip')}
            </span>
          </div>
        </Switch>
      </div>

      <AnimatePresence mode="wait">
        {!config.shouldStripMetadata && !isDisabled && documentItem ? (
          <Card className="px-2 my-2 pb-4 shadow-none border-1 dark:border-none">
            <motion.div {...slideDownTransition} className="space-y-4 pt-2">
              <div className="text-zinc-700 dark:text-zinc-400">
                <p className="text-xs italic">- {t('metadata.keepHint')}</p>
                <p className="text-xs italic">- {t('metadata.removeHint')}</p>
              </div>
              {METADATA_FIELDS.map((field) => (
                <div key={field}>
                  <TextInput
                    type="text"
                    label={t(`documentSettings.metadata.fields.${field}`)}
                    placeholder={t(
                      `documentSettings.metadata.placeholders.${field}`,
                    )}
                    value={config.metadata?.[field] ?? ''}
                    onChange={(evt) => {
                      const value = evt.target.value
                      updateConfig((draft) => {
                        draft.metadata = {
                          ...(draft.metadata ?? {}),
                          [field]: value,
                        }
                      })
                    }}
                    disabled={shouldDisableInput}
                  />
                </div>
              ))}
            </motion.div>
          </Card>
        ) : null}
      </AnimatePresence>
    </>
  )
}

export default Metadata
