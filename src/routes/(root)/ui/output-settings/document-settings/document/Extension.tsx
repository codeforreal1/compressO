import { SelectItem, SelectSection } from '@heroui/react'
import { useTranslation } from 'react-i18next'

import Select from '@/components/Select'
import {
  type DocumentOutputExtension,
  documentImageOutputExtensions,
  isDocumentImageExtension,
  isOfficeDocumentExtension,
} from '@/types/compression'
import { useDocumentConfig } from '../-useDocumentConfig'

type ExtensionProps = {
  mediaIndex: number
}

function Extension({ mediaIndex }: ExtensionProps) {
  const { t } = useTranslation()
  const { documentItem, config, shouldDisableInput, updateConfig } =
    useDocumentConfig(mediaIndex)
  const isOfficeDoc = isOfficeDocumentExtension(documentItem?.extension)

  return (
    <Select
      fullWidth
      label={t('extension.label')}
      value={isOfficeDoc ? '-' : config.convertToExtension}
      selectedKeys={[isOfficeDoc ? '-' : config.convertToExtension]}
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
      isDisabled={shouldDisableInput || isOfficeDoc}
    >
      <SelectItem key="-">{t('extension.sameAsInput')}</SelectItem>
      {!isOfficeDoc ? (
        <SelectSection title={t('outputSettings.tabs.document')} showDivider>
          <SelectItem key="pdf">PDF</SelectItem>
        </SelectSection>
      ) : null}
      {!isOfficeDoc ? (
        <SelectSection title={t('outputSettings.tabs.image')}>
          {documentImageOutputExtensions.map((ext) => (
            <SelectItem key={ext}>{ext.toUpperCase()}</SelectItem>
          ))}
        </SelectSection>
      ) : null}
    </Select>
  )
}

export default Extension
