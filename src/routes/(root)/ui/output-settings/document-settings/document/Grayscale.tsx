import { useTranslation } from 'react-i18next'

import Switch from '@/components/Switch'
import { useDocumentConfig } from '../-useDocumentConfig'

type GrayscaleProps = {
  mediaIndex: number
}

function Grayscale({ mediaIndex }: GrayscaleProps) {
  const { t } = useTranslation()
  const { config, shouldDisableInput, updateConfig } =
    useDocumentConfig(mediaIndex)

  return (
    <Switch
      isSelected={Boolean(config.grayscale)}
      onValueChange={(isSelected) =>
        updateConfig((draft) => {
          draft.grayscale = isSelected
        })
      }
      isDisabled={shouldDisableInput}
    >
      <p className="text-gray-600 dark:text-gray-400 text-sm mr-2 w-full">
        {t('documentSettings.grayscale.label')}
      </p>
    </Switch>
  )
}

export default Grayscale
