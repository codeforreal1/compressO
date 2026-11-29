import { useTranslation } from 'react-i18next'

import Switch from '@/components/Switch'
import {
  isDocumentImageExtension,
  isOfficeDocumentExtension,
} from '@/types/compression'
import { useDocumentConfig } from '../-useDocumentConfig'

type StripExtrasProps = {
  mediaIndex: number
}

function StripExtras({ mediaIndex }: StripExtrasProps) {
  const { t } = useTranslation()
  const { documentItem, config, shouldDisableInput, updateConfig } =
    useDocumentConfig(mediaIndex)
  const isOfficeDoc = isOfficeDocumentExtension(documentItem?.extension)
  const isDisabled =
    shouldDisableInput || isDocumentImageExtension(config.convertToExtension)

  return (
    <div className="space-y-3">
      <Switch
        isSelected={Boolean(config.stripThumbnails)}
        onValueChange={(isSelected) =>
          updateConfig((draft) => {
            draft.stripThumbnails = isSelected
          })
        }
        isDisabled={isDisabled}
      >
        <p className="text-gray-600 dark:text-gray-400 text-sm mr-2 w-full">
          {t('documentSettings.stripExtras.thumbnails')}
        </p>
      </Switch>
      <Switch
        isSelected={Boolean(config.stripAnnotations)}
        onValueChange={(isSelected) =>
          updateConfig((draft) => {
            draft.stripAnnotations = isSelected
          })
        }
        isDisabled={isDisabled}
      >
        <p className="text-gray-600 dark:text-gray-400 text-sm mr-2 w-full">
          {t('documentSettings.stripExtras.annotations')}
        </p>
      </Switch>
      {!isOfficeDoc ? (
        <Switch
          isSelected={Boolean(config.stripBookmarks)}
          onValueChange={(isSelected) =>
            updateConfig((draft) => {
              draft.stripBookmarks = isSelected
            })
          }
          isDisabled={isDisabled}
        >
          <p className="text-gray-600 dark:text-gray-400 text-sm mr-2 w-full">
            {t('documentSettings.stripExtras.bookmarks')}
          </p>
        </Switch>
      ) : null}
    </div>
  )
}

export default StripExtras
