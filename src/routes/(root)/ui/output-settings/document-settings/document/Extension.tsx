import { SelectItem, SelectSection } from '@heroui/react'
import { useTranslation } from 'react-i18next'

import Select from '@/components/Select'
import { extensions } from '@/types/compression'
import { useDocumentConfig } from '../-useDocumentConfig'

type ExtensionProps = {
  mediaIndex: number
}

function Extension({ mediaIndex }: ExtensionProps) {
  const { t } = useTranslation()
  const { config, shouldDisableInput, updateConfig } =
    useDocumentConfig(mediaIndex)

  return (
    <Select
      fullWidth
      label={t('extension.label')}
      value={config.convertToExtension}
      selectedKeys={[config.convertToExtension]}
      onChange={(evt) => {
        const value = evt.target.value as keyof typeof extensions.document | '-'
        if (value?.length > 0) {
          updateConfig((draft) => {
            draft.convertToExtension = value
          })
        }
      }}
      className="w-full"
      classNames={{
        label: '!text-gray-600 dark:!text-gray-400 text-sm',
      }}
      isDisabled={shouldDisableInput}
    >
      <SelectItem key="-">{t('extension.sameAsInput')}</SelectItem>
      <SelectSection>
        {Object.values(extensions.document).map((ext) => (
          <SelectItem key={ext}>{ext.toUpperCase()}</SelectItem>
        ))}
      </SelectSection>
    </Select>
  )
}

export default Extension
