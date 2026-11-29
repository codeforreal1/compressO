import { useTranslation } from 'react-i18next'

import Switch from '@/components/Switch'
import { useDocumentConfig } from '../-useDocumentConfig'

type StripExtrasProps = {
  mediaIndex: number
}

function StripExtras({ mediaIndex }: StripExtrasProps) {
  const { t } = useTranslation()
  const { config, shouldDisableInput, updateConfig } =
    useDocumentConfig(mediaIndex)

  return (
    <div className="space-y-3">
      <Switch
        isSelected={Boolean(config.stripThumbnails)}
        onValueChange={(isSelected) =>
          updateConfig((draft) => {
            draft.stripThumbnails = isSelected
          })
        }
        isDisabled={shouldDisableInput}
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
        isDisabled={shouldDisableInput}
      >
        <p className="text-gray-600 dark:text-gray-400 text-sm mr-2 w-full">
          {t('documentSettings.stripExtras.annotations')}
        </p>
      </Switch>
      <Switch
        isSelected={Boolean(config.stripBookmarks)}
        onValueChange={(isSelected) =>
          updateConfig((draft) => {
            draft.stripBookmarks = isSelected
          })
        }
        isDisabled={shouldDisableInput}
      >
        <p className="text-gray-600 dark:text-gray-400 text-sm mr-2 w-full">
          {t('documentSettings.stripExtras.bookmarks')}
        </p>
      </Switch>
    </div>
  )
}

export default StripExtras
