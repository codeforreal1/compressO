import { Divider } from '@heroui/react'
import { useTranslation } from 'react-i18next'
import { useSnapshot } from 'valtio'

import Switch from '@/components/Switch'
import { appProxy } from '@/routes/(root)/-state'
import { isDocumentImageExtension, isPdfExtension } from '@/types/compression'
import { useDocumentConfig } from '../-useDocumentConfig'

type MergePdfsProps = {
  mediaIndex: number
}

function MergePdfs({ mediaIndex }: MergePdfsProps) {
  const { t } = useTranslation()
  const {
    state: { media },
  } = useSnapshot(appProxy)
  const { config, shouldDisableInput, updateConfig } =
    useDocumentConfig(mediaIndex)

  const allDocuments =
    media.length >= 2 &&
    media.every((m) => m.type === 'document' && isPdfExtension(m.extension))
  const isImageOutput = isDocumentImageExtension(config.convertToExtension)

  // Only shown in batch settings when all items in the batch are PDFs (2+) and output is PDF
  if (mediaIndex !== -1 || !allDocuments || isImageOutput) return null

  return (
    <div>
      <Switch
        isSelected={Boolean(config.mergePdfs)}
        onValueChange={(isSelected) => {
          updateConfig((draft) => {
            draft.mergePdfs = isSelected
            // The merge takes whole PDFs, so a split set on a customized PDF is cleared
            if (isSelected) draft.splitPages = false
          })
          if (isSelected) {
            for (const mediaFile of appProxy.state.media) {
              if (mediaFile.type === 'document') {
                mediaFile.config.splitPages = false
              }
            }
          }
        }}
        isDisabled={shouldDisableInput}
      >
        <p className="text-gray-600 dark:text-gray-400 text-sm mr-2 w-full">
          {t('documentSettings.mergePdfs.label')}
        </p>
      </Switch>
      <Divider className="my-3" />
    </div>
  )
}

export default MergePdfs
