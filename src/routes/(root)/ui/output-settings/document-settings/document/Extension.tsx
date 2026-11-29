import { SelectItem, SelectSection } from '@heroui/react'
import { useTranslation } from 'react-i18next'

import Select from '@/components/Select'
import {
  type DocumentOutputExtension,
  documentImageOutputExtensions,
  extensions,
  isDocumentImageExtension,
} from '@/types/compression'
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
        const value = evt.target.value as DocumentOutputExtension
        if (value?.length > 0) {
          updateConfig((draft) => {
            draft.convertToExtension = value
            if (isDocumentImageExtension(value)) {
              draft.shouldUseTargetSize = false
            }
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
      <SelectSection title={t('outputSettings.tabs.document')} showDivider>
        {Object.values(extensions.document).map((ext) => (
          <SelectItem key={ext}>{ext.toUpperCase()}</SelectItem>
        ))}
      </SelectSection>
      <SelectSection title={t('outputSettings.tabs.image')}>
        {documentImageOutputExtensions.map((ext) => (
          <SelectItem key={ext}>{ext.toUpperCase()}</SelectItem>
        ))}
      </SelectSection>
    </Select>
  )
}

export default Extension
