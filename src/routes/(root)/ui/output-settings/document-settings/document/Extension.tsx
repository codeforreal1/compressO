import { SelectItem, SelectSection } from '@heroui/react'
import { useTranslation } from 'react-i18next'

import Select from '@/components/Select'
import { appProxy } from '@/routes/(root)/-state'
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
        if (!value?.length) return
        const isImageOutput = isDocumentImageExtension(value)
        updateConfig((draft) => {
          draft.convertToExtension = value
          if (isImageOutput) {
            draft.shouldUseTargetSize = false
            draft.mergePdfs = false
          }
        })
        // The batch's output format applies to every PDF of the batch, including customized ones
        // (their page edits & other settings stay theirs)
        if (mediaIndex === -1) {
          for (const mediaFile of appProxy.state.media) {
            if (
              mediaFile.type !== 'document' ||
              isOfficeDocumentExtension(mediaFile.extension)
            ) {
              continue
            }
            mediaFile.config.convertToExtension = value
            if (isImageOutput) {
              mediaFile.config.shouldUseTargetSize = false
              mediaFile.config.mergePdfs = false
            }
          }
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
